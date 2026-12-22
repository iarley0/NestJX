mod tls;
pub use tls::TlsConfig;

use std::{
    convert::Infallible,
    fmt,
    net::SocketAddr,
    pin::Pin,
    sync::{
        Arc,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    task::{Context, Poll},
    time::Instant,
};

use bytes::Bytes;
use http::{
    HeaderMap, HeaderValue, Method, StatusCode, Version,
    header::{AUTHORIZATION, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, HOST},
    uri::Authority,
};
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::{
    body::{Body, Frame, Incoming, SizeHint},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::conn::auto,
};
use nestjx_core::{
    CompressionConfig, CompressionEncoding, DispatchError, Error, IntoServerResponse, Limits,
    Metrics, Request, RequestId, RequestIdConfig, ResponseBody, ResponseStream, ServerConfig,
    ServerResponse, StreamCloseReason, is_safe_request_id,
};
use nestjx_edge::{CLAIMS_HEADER, EdgePipeline, REMAINING_HEADER};
use nestjx_router::Router;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    net::{TcpListener, TcpStream},
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    task::{JoinHandle, JoinSet},
    time::timeout,
};
use tokio_rustls::TlsAcceptor;

fn compress(
    body: Bytes,
    headers: &mut HeaderMap,
    accept_encoding: Option<&HeaderValue>,
    config: &CompressionConfig,
) -> Result<Option<(Bytes, &'static str)>, ()> {
    use http::header::{CONTENT_ENCODING, VARY};
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let already_encoded = headers.contains_key(CONTENT_ENCODING);
    let skipped_type = content_type.starts_with("text/event-stream")
        || ["image/", "video/", "audio/"]
            .iter()
            .any(|prefix| content_type.starts_with(prefix))
        || [
            "application/gzip",
            "application/zip",
            "application/zstd",
            "application/x-gzip",
        ]
        .iter()
        .any(|kind| content_type.starts_with(kind));
    let vary = headers
        .get_all(VARY)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .any(|value| value.eq_ignore_ascii_case("accept-encoding") || value == "*");
    if !vary {
        headers.append(VARY, HeaderValue::from_static("Accept-Encoding"));
    }
    if already_encoded || skipped_type || body.len() < config.threshold {
        return Ok(None);
    }
    let preferences = accept_encoding
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .split(',')
        .filter_map(|item| {
            let mut parts = item.trim().split(';');
            let name = parts.next()?.trim().to_ascii_lowercase();
            let quality = parts
                .find_map(|part| {
                    let (key, value) = part.trim().split_once('=')?;
                    key.eq_ignore_ascii_case("q")
                        .then(|| value.trim().parse::<f32>().ok())
                        .flatten()
                })
                .unwrap_or(1.0);
            (quality.is_finite() && (0.0..=1.0).contains(&quality)).then_some((name, quality))
        })
        .collect::<Vec<_>>();
    let quality = |name: &str| {
        preferences
            .iter()
            .find(|(encoding, _)| encoding == name)
            .or_else(|| preferences.iter().find(|(encoding, _)| encoding == "*"))
            .map_or(
                if name == "identity" { 1.0 } else { 0.0 },
                |(_, quality)| *quality,
            )
    };
    let encoding = config
        .encodings
        .iter()
        .filter_map(|encoding| {
            let (name, q) = match encoding {
                CompressionEncoding::Gzip => ("gzip", quality("gzip")),
                CompressionEncoding::Brotli => ("br", quality("br")),
                CompressionEncoding::Zstd => ("zstd", quality("zstd")),
            };
            (q > 0.0).then_some((*encoding, name, q))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2));
    let Some((encoding, name, q)) = encoding else {
        if !preferences.is_empty() && quality("identity") == 0.0 {
            return Err(());
        }
        return Ok(None);
    };
    if quality("identity") > q && quality("identity") > 0.0 {
        return Ok(None);
    }
    let level = config.level.min(11);
    let compressed = match encoding {
        CompressionEncoding::Gzip => {
            use std::io::Write;
            let mut output = Vec::with_capacity(body.len());
            let mut encoder =
                flate2::write::GzEncoder::new(&mut output, flate2::Compression::new(level.min(9)));
            encoder.write_all(&body).map_err(|_| ())?;
            encoder.finish().map_err(|_| ())?;
            Bytes::from(output)
        }
        CompressionEncoding::Brotli => {
            use std::io::Write;
            let mut output = Vec::with_capacity(body.len());
            {
                let mut encoder =
                    brotli::CompressorWriter::new(&mut output, 4096, level.min(11), 22);
                encoder.write_all(&body).map_err(|_| ())?;
            }
            Bytes::from(output)
        }
        CompressionEncoding::Zstd => {
            let level = match level {
                0 => zstd_codec::Level::FastDecode,
                1..=3 => zstd_codec::Level::Fast,
                4..=7 => zstd_codec::Level::Better,
                8..=10 => zstd_codec::Level::Best,
                _ => zstd_codec::Level::Max,
            };
            let mut output = Vec::with_capacity(body.len());
            zstd_codec::Encoder::new(level).compress(&body, &mut output);
            Bytes::from(output)
        }
    };
    Ok(Some((
        compressed,
        match name {
            "gzip" => "gzip",
            "br" => "br",
            _ => "zstd",
        },
    )))
}

#[derive(Debug)]
pub struct Server {
    pub address: SocketAddr,
    pub metrics: Arc<Metrics>,
    shutdown: watch::Sender<()>,
    task: JoinHandle<Result<(), Error>>,
}

impl Server {
    pub async fn bind<F, Fut, R>(
        address: SocketAddr,
        limits: Limits,
        router: Router,
        handler: F,
    ) -> Result<Self, Error>
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DispatchError>> + Send,
        R: IntoServerResponse,
    {
        Self::bind_with_tls(address, limits, None, router, handler).await
    }

    pub async fn bind_with_tls<F, Fut, R>(
        address: SocketAddr,
        limits: Limits,
        tls: Option<TlsConfig>,
        router: Router,
        handler: F,
    ) -> Result<Self, Error>
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DispatchError>> + Send,
        R: IntoServerResponse,
    {
        let config = ServerConfig {
            limits,
            ..ServerConfig::default()
        };
        Self::bind_with_config(address, config, tls, router, handler).await
    }

    pub async fn bind_with_config<F, Fut, R>(
        address: SocketAddr,
        config: ServerConfig,
        tls: Option<TlsConfig>,
        router: Router,
        handler: F,
    ) -> Result<Self, Error>
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DispatchError>> + Send,
        R: IntoServerResponse,
    {
        Self::bind_with_pipeline(
            address,
            config,
            tls,
            router,
            EdgePipeline::default(),
            handler,
        )
        .await
    }

    pub async fn bind_with_pipeline<F, Fut, R>(
        address: SocketAddr,
        config: ServerConfig,
        tls: Option<TlsConfig>,
        router: Router,
        pipeline: EdgePipeline,
        handler: F,
    ) -> Result<Self, Error>
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<R, DispatchError>> + Send,
        R: IntoServerResponse,
    {
        config.validate()?;
        let limits = config.limits;
        let compression = config.compression.clone();
        let tls = tls.map(|cfg| cfg.acceptor(&limits));
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let metrics = Arc::new(Metrics {
            edge_short_circuits: pipeline
                .layer_names()
                .map(|name| (name, AtomicU64::new(0)))
                .collect(),
            ..Metrics::default()
        });
        metrics
            .latency_enabled
            .store(config.latency_metrics, Relaxed);
        let app = Arc::new(App {
            handler,
            router,
            pipeline,
            limits,
            compression,
            request_id: config.request_id,
            metrics: metrics.clone(),
            capacity: Arc::new(Semaphore::new(limits.max_concurrent_requests)),
        });
        let (shutdown, mut stop) = watch::channel(());
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            let streams = limits
                .max_concurrent_streams
                .map(|max| (max, watch::Sender::new(())));
            loop {
                tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    Some(result) = connections.join_next(), if !connections.is_empty() => {
                        result.map_err(|e| Error::Task(e.to_string()))?;
                    }
                    accepted = listener.accept(), if connections.len() < limits.max_connections => {
                        let (socket, peer) = accepted?;
                        let app = app.clone();
                        let stop = stop.clone();
                        let tls = tls.clone();
                        let http2 = streams.as_ref().map(|(max, force)| (*max, StreamExecutor(force.subscribe())));
                        tracing::debug!(%peer, open_connections = connections.len() + 1, "connection accepted");
                        connections.spawn(async move {
                            let _connection = Count::new(&app.metrics.connections);
                            if let Some(tls) = tls {
                                Box::pin(app.https(socket, peer, stop, tls, http2)).await;
                            } else if let Some((max, executor)) = http2 {
                                Box::pin(app.auto(socket, peer, stop, max, auto::Builder::new(executor))).await;
                            } else {
                                app.http1(socket, stop).await;
                            }
                        });
                    }
                }
            }
            drop(listener);
            tracing::info!(
                connections = app.metrics.connections.load(Relaxed),
                active_requests = app.metrics.active.load(Relaxed),
                active_streams = app.metrics.active_streams.load(Relaxed),
                "graceful shutdown initiated"
            );
            let drain = async {
                while let Some(result) = connections.join_next().await {
                    result.map_err(|e| Error::Task(e.to_string()))?;
                }
                Ok::<_, Error>(())
            };
            match timeout(limits.shutdown_timeout, drain).await {
                Ok(result) => {
                    tracing::info!("graceful shutdown drained cleanly");
                    result?;
                }
                Err(_) => {
                    tracing::warn!(
                        remaining_connections = connections.len(),
                        "shutdown deadline elapsed; aborting remaining connections"
                    );
                    connections.shutdown().await;
                }
            }
            if let Some((_, force)) = streams {
                force.send_replace(());
                force.closed().await;
            }
            Ok(())
        });
        Ok(Self {
            address,
            metrics,
            shutdown,
            task,
        })
    }

    pub async fn stop(self) -> Result<(), Error> {
        let _ = self.shutdown.send(());
        self.task.await.map_err(|e| Error::Task(e.to_string()))?
    }
}

// Hyper spawns HTTP/2 streams independently of the connection task.
#[derive(Clone)]
struct StreamExecutor(watch::Receiver<()>);

impl<F: Future<Output = ()> + Send + 'static> hyper::rt::Executor<F> for StreamExecutor {
    fn execute(&self, future: F) {
        let mut force = self.0.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = force.changed() => (),
                _ = future => (),
            }
        });
    }
}

struct Count<'a>(&'a AtomicU64);

impl<'a> Count<'a> {
    fn new(counter: &'a AtomicU64) -> Self {
        counter.fetch_add(1, Relaxed);
        Self(counter)
    }
}

impl Drop for Count<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
    }
}

struct ActiveRequestGuard {
    metrics: Arc<Metrics>,
}

impl ActiveRequestGuard {
    fn new(metrics: Arc<Metrics>) -> Self {
        metrics.active.fetch_add(1, Relaxed);
        Self { metrics }
    }
}

impl Drop for ActiveRequestGuard {
    fn drop(&mut self) {
        self.metrics.active.fetch_sub(1, Relaxed);
    }
}

#[derive(Debug)]
enum StreamBodyError {
    Aborted,
    LengthMismatch,
}

impl fmt::Display for StreamBodyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Aborted => f.write_str("response stream aborted"),
            Self::LengthMismatch => f.write_str("response stream exceeded content-length"),
        }
    }
}

impl std::error::Error for StreamBodyError {}

struct ActiveStream {
    id: RequestId,
    rx: mpsc::Receiver<Bytes>,
    abort_rx: Option<oneshot::Receiver<()>>,
    clean_eof: Arc<AtomicBool>,
    producer_closed: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    remaining_len: Option<u64>,
    bytes_sent: u64,
    finished: bool,
    reason: StreamCloseReason,
    on_close: Option<Box<dyn FnOnce(StreamCloseReason) + Send + Sync>>,
    metrics: Arc<Metrics>,
    _permit: OwnedSemaphorePermit,
    _active_guard: ActiveRequestGuard,
}

impl ActiveStream {
    fn new(
        id: RequestId,
        stream: ResponseStream,
        metrics: Arc<Metrics>,
        permit: OwnedSemaphorePermit,
        active_guard: ActiveRequestGuard,
    ) -> Self {
        metrics.active_streams.fetch_add(1, Relaxed);
        tracing::debug!(
            request_id = %id,
            content_length = ?stream.content_length,
            "response stream started"
        );
        Self {
            id,
            rx: stream.rx,
            abort_rx: Some(stream.abort_rx),
            clean_eof: stream.clean_eof,
            producer_closed: stream.closed_by_js,
            cancelled: stream.cancelled,
            remaining_len: stream.content_length,
            bytes_sent: 0,
            finished: false,
            reason: StreamCloseReason::ClientDisconnected,
            on_close: stream.on_close,
            metrics,
            _permit: permit,
            _active_guard: active_guard,
        }
    }
}

impl Body for ActiveStream {
    type Data = Bytes;
    type Error = StreamBodyError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        if self.finished {
            return Poll::Ready(None);
        }
        if let Some(abort_rx) = &mut self.abort_rx {
            match Pin::new(abort_rx).poll(cx) {
                Poll::Ready(Ok(())) => {
                    self.abort_rx = None;
                    self.reason = StreamCloseReason::Aborted;
                    self.finished = true;
                    self.metrics.failed.fetch_add(1, Relaxed);
                    tracing::debug!(
                        request_id = %self.id,
                        bytes_sent = self.bytes_sent,
                        "response stream aborted"
                    );
                    return Poll::Ready(Some(Err(StreamBodyError::Aborted)));
                }
                Poll::Ready(Err(_)) => {
                    self.abort_rx = None;
                }
                Poll::Pending => {}
            }
        }
        loop {
            match self.rx.poll_recv(cx) {
                Poll::Ready(Some(chunk)) => {
                    if chunk.is_empty() {
                        continue;
                    }
                    let len = u64::try_from(chunk.len()).unwrap_or(u64::MAX);
                    if let Some(rem) = self.remaining_len {
                        if len > rem {
                            self.reason = StreamCloseReason::Aborted;
                            self.finished = true;
                            self.metrics.failed.fetch_add(1, Relaxed);
                            tracing::warn!(
                                request_id = %self.id,
                                bytes_sent = self.bytes_sent,
                                "response stream exceeded declared content length"
                            );
                            return Poll::Ready(Some(Err(StreamBodyError::LengthMismatch)));
                        }
                        self.remaining_len = Some(rem - len);
                    }
                    self.bytes_sent = self.bytes_sent.saturating_add(len);
                    return Poll::Ready(Some(Ok(Frame::data(chunk))));
                }
                Poll::Ready(None) => {
                    let exact_match = self.remaining_len.is_none_or(|rem| rem == 0);
                    if self.clean_eof.load(Acquire) && exact_match {
                        self.reason = StreamCloseReason::Completed;
                        self.finished = true;
                        tracing::debug!(
                            request_id = %self.id,
                            bytes_sent = self.bytes_sent,
                            "response stream completed"
                        );
                        return Poll::Ready(None);
                    }
                    self.reason = StreamCloseReason::Aborted;
                    self.finished = true;
                    self.metrics.failed.fetch_add(1, Relaxed);
                    tracing::warn!(
                        request_id = %self.id,
                        bytes_sent = self.bytes_sent,
                        "response stream closed before clean EOF"
                    );
                    return Poll::Ready(Some(Err(StreamBodyError::Aborted)));
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.finished
    }

    fn size_hint(&self) -> SizeHint {
        match self.remaining_len {
            Some(len) => SizeHint::with_exact(len),
            None => SizeHint::default(),
        }
    }
}

impl Drop for ActiveStream {
    fn drop(&mut self) {
        self.metrics.active_streams.fetch_sub(1, Relaxed);
        let reason = if self.finished {
            self.reason
        } else if self.producer_closed.load(Acquire) {
            StreamCloseReason::Aborted
        } else {
            self.metrics.stream_disconnects.fetch_add(1, Relaxed);
            self.cancelled.store(true, Release);
            tracing::debug!(
                request_id = %self.id,
                bytes_sent = self.bytes_sent,
                "response stream cancelled by client disconnect or shutdown"
            );
            StreamCloseReason::ClientDisconnected
        };
        if let Some(on_close) = self.on_close.take() {
            on_close(reason);
        }
    }
}

enum HyperBody {
    Full(Full<Bytes>),
    Stream(Box<ActiveStream>),
}

impl Body for HyperBody {
    type Data = Bytes;
    type Error = StreamBodyError;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match &mut *self {
            Self::Full(body) => Pin::new(body)
                .poll_frame(cx)
                .map_err(|never| match never {}),
            Self::Stream(stream) => Pin::new(stream).poll_frame(cx),
        }
    }

    fn is_end_stream(&self) -> bool {
        match self {
            Self::Full(body) => body.is_end_stream(),
            Self::Stream(stream) => stream.is_end_stream(),
        }
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Full(body) => body.size_hint(),
            Self::Stream(stream) => stream.size_hint(),
        }
    }
}

struct App<F> {
    handler: F,
    router: Router,
    pipeline: EdgePipeline,
    limits: Limits,
    compression: Option<CompressionConfig>,
    request_id: RequestIdConfig,
    metrics: Arc<Metrics>,
    capacity: Arc<Semaphore>,
}

impl<F, Fut, R> App<F>
where
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<R, DispatchError>> + Send,
    R: IntoServerResponse,
{
    fn resolve_request_id(&self, headers: &HeaderMap, id_num: u64) -> RequestId {
        if self.request_id.enabled && self.request_id.trust_incoming {
            let mut values = headers.get_all(&self.request_id.header).iter();
            if let Some(first) = values.next()
                && values.next().is_none()
                && is_safe_request_id(first.as_bytes())
            {
                return RequestId::Propagated(first.clone());
            }
        }
        RequestId::Generated(id_num)
    }

    async fn https(
        self: &Arc<Self>,
        socket: TcpStream,
        peer: SocketAddr,
        mut stop: watch::Receiver<()>,
        tls: TlsAcceptor,
        http2: Option<(u32, StreamExecutor)>,
    ) {
        let handshake = tokio::select! {
            _ = stop.changed() => return,
            result = timeout(self.limits.request_timeout, tls.accept(socket)) => result,
        };
        let socket = match handshake {
            Ok(Ok(socket)) => socket,
            Ok(Err(err)) => {
                tracing::warn!(%peer, error = %err, "TLS handshake failed");
                return;
            }
            Err(_) => {
                tracing::warn!(%peer, "TLS handshake timed out");
                return;
            }
        };
        let alpn = socket.get_ref().1.alpn_protocol();
        if let Some((max, executor)) = http2
            && alpn == Some(b"h2")
        {
            tracing::debug!(%peer, protocol = "h2", "TLS ALPN negotiated");
            self.auto(
                socket,
                peer,
                stop,
                max,
                auto::Builder::new(executor).http2_only(),
            )
            .await;
        } else {
            tracing::debug!(%peer, protocol = "http/1.1", "TLS ALPN negotiated");
            self.http1(socket, stop).await;
        }
    }

    async fn http1(
        self: &Arc<Self>,
        socket: impl AsyncRead + AsyncWrite + Unpin,
        mut stop: watch::Receiver<()>,
    ) {
        let conn = http1::Builder::new()
            .timer(TokioTimer::new())
            .max_header_size(16 * 1024)
            .header_read_timeout(self.limits.request_timeout)
            .keep_alive(true)
            .serve_connection(TokioIo::new(socket), service_fn(|req| self.serve(req)));
        tokio::pin!(conn);
        tokio::select! {
            _ = &mut conn => (),
            _ = stop.changed() => {
                conn.as_mut().graceful_shutdown();
                let _ = conn.await;
            }
        }
    }

    async fn auto(
        self: &Arc<Self>,
        socket: impl AsyncRead + AsyncWrite + Unpin + Send + 'static,
        peer: SocketAddr,
        mut stop: watch::Receiver<()>,
        max: u32,
        mut builder: auto::Builder<StreamExecutor>,
    ) {
        builder
            .http1()
            .timer(TokioTimer::new())
            .max_buf_size(16 * 1024)
            .header_read_timeout(self.limits.request_timeout);
        builder
            .http2()
            .max_concurrent_streams(max)
            .max_header_list_size(16 * 1024);
        let first = tokio::sync::Notify::new();
        let service = service_fn(|req| {
            first.notify_one();
            let app = self.clone();
            async move { app.serve(req).await }
        });
        let conn = builder.serve_connection(TokioIo::new(socket), service);
        tokio::pin!(conn);
        // Auto detection and the HTTP/2 preface precede request dispatch.
        tokio::select! {
            _ = &mut conn => return,
            _ = stop.changed() => (),
            result = timeout(self.limits.request_timeout, first.notified()) => {
                if result.is_err() {
                    tracing::warn!(%peer, "HTTP/2 preface or first request timed out");
                    return;
                }
                tokio::select! {
                    _ = &mut conn => return,
                    _ = stop.changed() => (),
                }
            }
        }
        conn.as_mut().graceful_shutdown();
        let _ = conn.await;
    }

    async fn serve(
        &self,
        mut req: http::Request<Incoming>,
    ) -> Result<http::Response<HyperBody>, Infallible> {
        // No external value may enter the trusted edge context, even with an empty pipeline.
        req.headers_mut().remove(CLAIMS_HEADER);
        req.headers_mut().remove(REMAINING_HEADER);
        let version = req.version();
        let h2 = version == Version::HTTP_2;
        let is_head = req.method() == Method::HEAD;
        let accept_encoding = self
            .compression
            .as_ref()
            .and_then(|_| req.headers().get(http::header::ACCEPT_ENCODING).cloned());
        let started = self
            .metrics
            .latency_enabled
            .load(Relaxed)
            .then(Instant::now);
        let id_num = self.metrics.requests.fetch_add(1, Relaxed) + 1;
        let request_id = self.resolve_request_id(req.headers(), id_num);
        let result = timeout(
            self.limits.request_timeout,
            self.dispatch(request_id.clone(), req),
        )
        .await;
        let response = match result {
            Ok(Ok((response, permit, active_guard))) => {
                let (mut parts, body) = response.into_parts();
                if self.request_id.enabled
                    && self.request_id.echo
                    && !parts.headers.contains_key(&self.request_id.header)
                {
                    parts
                        .headers
                        .insert(self.request_id.header.clone(), request_id.to_header_value());
                }
                self.metrics.record_status(parts.status);
                if let Some(started) = started {
                    self.metrics.record_latency(started.elapsed());
                }
                tracing::debug!(
                    request_id = %request_id,
                    status = parts.status.as_u16(),
                    h2,
                    "request dispatched"
                );
                match body {
                    ResponseBody::Buffered(bytes) => {
                        drop(active_guard);
                        drop(permit);
                        if let Some(config) = &self.compression {
                            let mut parts = parts;
                            match compress(
                                bytes.clone(),
                                &mut parts.headers,
                                accept_encoding.as_ref(),
                                config,
                            ) {
                                Ok(Some((body, encoding))) => {
                                    if let Ok(value) = HeaderValue::from_str(encoding) {
                                        parts.headers.insert(http::header::CONTENT_ENCODING, value);
                                        parts.headers.remove(CONTENT_LENGTH);
                                        parts
                                            .headers
                                            .insert(CONTENT_LENGTH, HeaderValue::from(body.len()));
                                    }
                                    return Ok(http::Response::from_parts(
                                        parts,
                                        HyperBody::Full(Full::new(body)),
                                    ));
                                }
                                Ok(None) => {}
                                Err(()) => {
                                    let mut response = http::Response::new(HyperBody::Full(
                                        Full::new(Bytes::new()),
                                    ));
                                    *response.status_mut() = StatusCode::NOT_ACCEPTABLE;
                                    response.headers_mut().insert(
                                        http::header::VARY,
                                        HeaderValue::from_static("Accept-Encoding"),
                                    );
                                    return Ok(response);
                                }
                            }
                            return Ok(http::Response::from_parts(
                                parts,
                                HyperBody::Full(Full::new(bytes)),
                            ));
                        }
                        http::Response::from_parts(parts, HyperBody::Full(Full::new(bytes)))
                    }
                    ResponseBody::Stream(stream) => {
                        if is_head {
                            if let Some(len) = stream.content_length
                                && !parts.headers.contains_key(CONTENT_LENGTH)
                            {
                                parts.headers.insert(CONTENT_LENGTH, HeaderValue::from(len));
                            }
                            stream.closed_by_js.store(true, Release);
                            if let Some(on_close) = stream.on_close {
                                on_close(StreamCloseReason::Completed);
                            }
                            drop(active_guard);
                            drop(permit);
                            http::Response::from_parts(
                                parts,
                                HyperBody::Full(Full::new(Bytes::new())),
                            )
                        } else {
                            let active_stream = ActiveStream::new(
                                request_id,
                                stream,
                                self.metrics.clone(),
                                permit,
                                active_guard,
                            );
                            http::Response::from_parts(
                                parts,
                                HyperBody::Stream(Box::new(active_stream)),
                            )
                        }
                    }
                }
            }
            Err(_) => {
                self.metrics.timed_out.fetch_add(1, Relaxed);
                tracing::warn!(
                    request_id = %request_id,
                    timeout_ms = self.limits.request_timeout.as_millis(),
                    h2,
                    "request timed out (504)"
                );
                self.error_response(&request_id, StatusCode::GATEWAY_TIMEOUT, version, started)
            }
            Ok(Err(status)) => {
                match status {
                    StatusCode::GATEWAY_TIMEOUT => {
                        self.metrics.timed_out.fetch_add(1, Relaxed);
                    }
                    StatusCode::INTERNAL_SERVER_ERROR => {
                        self.metrics.failed.fetch_add(1, Relaxed);
                    }
                    StatusCode::SERVICE_UNAVAILABLE => {
                        self.metrics.rejected.fetch_add(1, Relaxed);
                        self.metrics.rejected_overload.fetch_add(1, Relaxed);
                        tracing::warn!(
                            request_id = %request_id,
                            h2,
                            "request rejected due to overload (503)"
                        );
                    }
                    _ => {
                        self.metrics.rejected.fetch_add(1, Relaxed);
                    }
                }
                self.error_response(&request_id, status, version, started)
            }
        };
        Ok(response)
    }

    fn error_response(
        &self,
        request_id: &RequestId,
        status: StatusCode,
        version: Version,
        started: Option<Instant>,
    ) -> http::Response<HyperBody> {
        let mut response = http::Response::new(HyperBody::Full(Full::new(Bytes::from_static(
            status.canonical_reason().unwrap_or_default().as_bytes(),
        ))));
        *response.status_mut() = status;
        // The request body may still be unread.
        if version != Version::HTTP_2 {
            response
                .headers_mut()
                .insert(CONNECTION, HeaderValue::from_static("close"));
        }
        if self.request_id.enabled && self.request_id.echo {
            response
                .headers_mut()
                .insert(self.request_id.header.clone(), request_id.to_header_value());
        }
        self.metrics.record_status(status);
        if let Some(started) = started {
            self.metrics.record_latency(started.elapsed());
        }
        response
    }

    async fn dispatch(
        &self,
        id: RequestId,
        mut req: http::Request<Incoming>,
    ) -> Result<(ServerResponse, OwnedSemaphorePermit, ActiveRequestGuard), StatusCode> {
        let permit = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let active_guard = ActiveRequestGuard::new(self.metrics.clone());
        let version = req.version();
        if version == Version::HTTP_2 && !req.headers().contains_key(HOST) {
            let authority = req.uri().authority().ok_or(StatusCode::BAD_REQUEST)?;
            let host =
                HeaderValue::from_str(authority.as_str()).map_err(|_| StatusCode::BAD_REQUEST)?;
            req.headers_mut().insert(HOST, host);
        }
        let headers = req.headers();
        // Reject ambiguous singleton headers before passing them to handlers.
        if [HOST, AUTHORIZATION, CONTENT_TYPE]
            .iter()
            .any(|name| headers.get_all(name).iter().nth(1).is_some())
        {
            return Err(StatusCode::BAD_REQUEST);
        }
        if let Some(value) = headers.get(HOST) {
            let host =
                Authority::try_from(value.as_bytes()).map_err(|_| StatusCode::BAD_REQUEST)?;
            if host.host().is_empty()
                || host.as_str().contains(['@', ','])
                || (host.as_str() != host.host() && host.port().is_none())
                || req.uri().authority().is_some_and(|target| target != &host)
            {
                return Err(StatusCode::BAD_REQUEST);
            }
        } else if version == Version::HTTP_11 {
            return Err(StatusCode::BAD_REQUEST);
        }
        let route = self
            .router
            .resolve(req.method(), req.uri())
            .ok_or(StatusCode::NOT_FOUND)?;
        let (parts, body) = req.into_parts();
        let max = self.limits.max_body_bytes;
        if body.size_hint().lower() > max as u64 {
            return Err(StatusCode::PAYLOAD_TOO_LARGE);
        }
        let body = Limited::new(body, max)
            .collect()
            .await
            .map_err(|e| {
                if e.is::<LengthLimitError>() {
                    StatusCode::PAYLOAD_TOO_LARGE
                } else {
                    StatusCode::BAD_REQUEST
                }
            })?
            .to_bytes();
        let meta = route.meta;
        let mut request = Request {
            id,
            version,
            method: parts.method,
            uri: parts.uri,
            headers: parts.headers,
            route,
            body,
        };
        let decision = self.pipeline.on_request(&mut request, &meta);
        let remaining = request.headers.remove(REMAINING_HEADER);
        let mut response = if let Some((layer, response)) = decision {
            if let Some(counter) = self.metrics.edge_short_circuits.get(layer) {
                counter.fetch_add(1, Relaxed);
            }
            response
        } else {
            // The handler takes ownership. Only retain a snapshot when response hooks can run.
            let snapshot = (!self.pipeline.is_empty()).then(|| request.clone());
            let mut response = (self.handler)(request)
                .await
                .map_err(|e| e.status())?
                .into_server_response();
            if let Some(request) = snapshot {
                self.pipeline.on_response(&request, &mut response, &meta);
            }
            response
        };
        // Per-request values must never be stored in a cached response.
        if let Some(value) = remaining {
            response
                .headers_mut()
                .insert("x-ratelimit-remaining", value);
        }
        Ok((response, permit, active_guard))
    }
}
