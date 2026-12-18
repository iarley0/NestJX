#![cfg(test)]

use std::{
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{AtomicBool, Ordering::Release},
    },
    time::Duration,
};

use bytes::Bytes;
use http::Method;
use nestjx_core::{Limits, Response, ResponseBody, ResponseStream, ServerResponse};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;
use rustls::{ClientConfig, RootCertStore};
use tokio::{
    io::AsyncWriteExt,
    net::TcpStream,
    sync::{Notify, mpsc, oneshot},
    time::timeout,
};
use tokio_rustls::TlsConnector;
use tracing::{Event, Metadata, Subscriber, span, subscriber::Interest};

struct RecordingSubscriber {
    messages: Arc<StdMutex<Vec<String>>>,
}

impl Subscriber for RecordingSubscriber {
    fn enabled(&self, _metadata: &Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, _span: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }
    fn record(&self, _span: &span::Id, _values: &span::Record<'_>) {}
    fn record_follows_from(&self, _span: &span::Id, _follows: &span::Id) {}
    fn event(&self, event: &Event<'_>) {
        if !event.metadata().target().starts_with("nestjx_") {
            return;
        }
        struct MsgVisitor(String);
        impl tracing::field::Visit for MsgVisitor {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                if field.name() == "message" {
                    self.0 = format!("{value:?}");
                }
            }
        }
        let mut visitor = MsgVisitor(String::new());
        event.record(&mut visitor);
        if !visitor.0.is_empty() {
            self.messages.lock().unwrap().push(visitor.0);
        }
    }
    fn enter(&self, _span: &span::Id) {}
    fn exit(&self, _span: &span::Id) {}
    fn register_callsite(&self, _metadata: &'static Metadata<'static>) -> Interest {
        Interest::always()
    }
}

#[tokio::test]
async fn emits_structured_tracing_events_across_lifecycle() {
    let messages = Arc::new(StdMutex::new(Vec::new()));
    tracing::subscriber::set_global_default(RecordingSubscriber {
        messages: messages.clone(),
    })
    .unwrap();

    let id = rcgen::generate_simple_self_signed(vec!["localhost".into()]).unwrap();
    let tls = TlsConfig::from_pem(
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
    let connector = TlsConnector::from(Arc::new(client));

    let mut router = Router::default();
    router.register(Method::GET, "/ok").unwrap();
    router.register(Method::GET, "/hold").unwrap();
    router.register(Method::GET, "/stream").unwrap();

    let entered = Arc::new(Notify::new());
    let entered_ref = entered.clone();
    let server = Server::bind_with_tls(
        ([127, 0, 0, 1], 0).into(),
        Limits {
            max_concurrent_requests: 1,
            max_concurrent_streams: Some(4),
            request_timeout: Duration::from_millis(120),
            ..Limits::default()
        },
        Some(tls),
        router,
        move |req| {
            let entered = entered_ref.clone();
            async move {
                match req.uri.path() {
                    "/hold" => {
                        entered.notify_one();
                        tokio::time::sleep(Duration::from_millis(400)).await;
                        Ok(ServerResponse::new(ResponseBody::Buffered(
                            Bytes::from_static(b"late"),
                        )))
                    }
                    "/stream" => {
                        let (tx, rx) = mpsc::channel(2);
                        let (_abort_tx, abort_rx) = oneshot::channel();
                        let clean_eof = Arc::new(AtomicBool::new(false));
                        let clean_clone = clean_eof.clone();
                        tokio::spawn(async move {
                            let _ = tx.send(Bytes::from_static(b"chunk")).await;
                            clean_clone.store(true, Release);
                        });
                        Ok(ServerResponse::new(ResponseBody::Stream(ResponseStream {
                            rx,
                            abort_rx,
                            clean_eof,
                            closed_by_js: Arc::new(AtomicBool::new(false)),
                            cancelled: Arc::new(AtomicBool::new(false)),
                            content_length: None,
                            on_close: None,
                        })))
                    }
                    _ => Ok(Response::new(Bytes::from_static(b"ok")).map(ResponseBody::Buffered)),
                }
            }
        },
    )
    .await
    .unwrap();

    let tcp = TcpStream::connect(server.address).await.unwrap();
    let tls_stream = connector
        .connect("localhost".try_into().unwrap(), tcp)
        .await
        .unwrap();
    let (mut h2, conn) = h2::client::handshake(tls_stream).await.unwrap();
    tokio::spawn(conn);

    // 1. Normal request + stream completion
    let req_ok = http::Request::builder()
        .uri("https://localhost/ok")
        .body(())
        .unwrap();
    let (resp_ok, _) = h2.send_request(req_ok, true).unwrap();
    assert_eq!(resp_ok.await.unwrap().status(), 200);

    let req_stream = http::Request::builder()
        .uri("https://localhost/stream")
        .body(())
        .unwrap();
    let (resp_stream, _) = h2.send_request(req_stream, true).unwrap();
    let mut stream_body = resp_stream.await.unwrap().into_body();
    let mut chunks = Vec::new();
    while let Some(chunk) = stream_body.data().await {
        chunks.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(chunks, b"chunk");

    // 2. Overload (503) + Timeout (504)
    let req_hold = http::Request::builder()
        .uri("https://localhost/hold")
        .body(())
        .unwrap();
    let (resp_hold, _) = h2.send_request(req_hold, true).unwrap();
    timeout(Duration::from_secs(2), entered.notified())
        .await
        .unwrap();

    let req_busy = http::Request::builder()
        .uri("https://localhost/ok")
        .body(())
        .unwrap();
    let (resp_busy, _) = h2.send_request(req_busy, true).unwrap();
    assert_eq!(resp_busy.await.unwrap().status(), 503);
    assert_eq!(resp_hold.await.unwrap().status(), 504);

    drop(h2);
    // Also exercise plain HTTP/1.1 connection accept + stream disconnect
    let mut raw = TcpStream::connect(server.address).await.unwrap();
    let _ = raw.write_all(b"x").await;
    drop(raw);

    server.stop().await.unwrap();

    let recorded = messages.lock().unwrap().join(" | ");
    assert!(recorded.contains("connection accepted"), "{recorded}");
    assert!(recorded.contains("TLS ALPN negotiated"), "{recorded}");
    assert!(recorded.contains("request dispatched"), "{recorded}");
    assert!(recorded.contains("response stream started"), "{recorded}");
    assert!(recorded.contains("response stream completed"), "{recorded}");
    assert!(recorded.contains("overload (503)"), "{recorded}");
    assert!(recorded.contains("timed out (504)"), "{recorded}");
    assert!(
        recorded.contains("graceful shutdown initiated"),
        "{recorded}"
    );
    assert!(
        recorded.contains("graceful shutdown drained cleanly"),
        "{recorded}"
    );
}
