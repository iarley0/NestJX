use std::{
    collections::HashMap,
    fmt,
    sync::{
        Arc, Mutex as StdMutex,
        atomic::{
            AtomicBool, AtomicU64,
            Ordering::{Acquire, Relaxed, Release},
        },
    },
    time::Duration,
};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, StatusCode, Version, header};
use napi::{
    Error, Result, Status,
    bindgen_prelude::{Buffer, BufferSlice, FnArgs},
    threadsafe_function::{ThreadsafeFunction, ThreadsafeFunctionCallMode},
};
use napi_derive::napi;
use nestjx_core::{
    CompressionConfig, CompressionEncoding, DispatchError, Limits, Metrics, Request,
    RequestIdConfig, Response, ResponseBody, ResponseStream, RouteMeta, ServerConfig,
    ServerResponse, StreamCloseReason,
};
use nestjx_edge::{EdgePipeline, JwtAuthLayer, RateLimitLayer, ResponseCacheLayer};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};

#[napi]
pub const BINDING_VERSION: u32 = 5;

#[napi(object)]
#[expect(missing_debug_implementations, reason = "contains a verification key")]
pub struct JwtOptions {
    pub algorithm: String,
    pub key: String,
    pub issuer: String,
    pub audience: String,
}

#[napi(object)]
#[derive(Debug)]
pub struct RateLimitOptions {
    pub capacity: u32,
    pub refill_per_second: u32,
}

#[napi(object)]
#[derive(Debug)]
pub struct CacheOptions {
    pub max_bytes: u32,
}

#[napi(object)]
#[derive(Default)]
#[expect(missing_debug_implementations, reason = "contains JWT configuration")]
pub struct EdgeOptions {
    pub jwt: Option<JwtOptions>,
    pub rate_limit: Option<RateLimitOptions>,
    pub cache: Option<CacheOptions>,
}

#[napi(object)]
#[derive(Debug, Default)]
pub struct EdgeRoute {
    pub auth: Option<bool>,
    pub rate_limit: Option<RateLimitOptions>,
    pub cache_ttl_ms: Option<u32>,
}

#[napi(object)]
#[expect(
    missing_debug_implementations,
    reason = "contains TLS private key material"
)]
pub struct Options {
    pub edge: Option<EdgeOptions>,
    pub dispatch_unmatched: Option<bool>,
    pub max_connections: Option<u32>,
    pub max_concurrent_requests: Option<u32>,
    pub max_body_bytes: Option<u32>,
    pub request_timeout_ms: Option<u32>,
    pub shutdown_timeout_ms: Option<u32>,
    pub max_concurrent_streams: Option<u32>,
    pub stream_channel_capacity: Option<u32>,
    pub tls_cert: Option<Buffer>,
    pub tls_key: Option<Buffer>,
    pub request_id_enabled: Option<bool>,
    pub request_id_header: Option<String>,
    pub request_id_trust_incoming: Option<bool>,
    pub request_id_echo: Option<bool>,
    pub latency_metrics: Option<bool>,
    pub compression_enabled: Option<bool>,
    pub compression_threshold: Option<u32>,
    pub compression_level: Option<u32>,
    pub compression_gzip: Option<bool>,
    pub compression_brotli: Option<bool>,
    pub compression_zstd: Option<bool>,
}

#[napi(object)]
#[derive(Debug)]
pub struct Route {
    pub edge: Option<EdgeRoute>,
    pub method: String,
    pub path: String,
}

#[napi(object)]
#[derive(Debug)]
pub struct Header {
    pub name: String,
    pub value: String,
}

#[napi(object, object_from_js = false)]
#[expect(
    missing_debug_implementations,
    reason = "napi Buffer has no Debug implementation"
)]
pub struct NativeRequest {
    pub id: String,
    pub http_version_major: u8,
    pub method: String,
    pub path: String,
    pub query: String,
    pub route: String,
    pub params: HashMap<String, String>,
    pub headers: Vec<Header>,
    pub body: Buffer,
}

#[derive(Debug)]
struct StreamInner {
    tx: Option<mpsc::Sender<Bytes>>,
    abort_tx: Option<oneshot::Sender<()>>,
    permit: Option<OwnedSemaphorePermit>,
}

#[napi]
#[derive(Debug)]
pub struct StreamWriter {
    #[napi(readonly)]
    pub id: i64,
    inner: StdMutex<StreamInner>,
    clean_eof: Arc<AtomicBool>,
    closed_by_js: Arc<AtomicBool>,
    cancelled: Arc<AtomicBool>,
    stop_tx: Arc<watch::Sender<bool>>,
}

impl StreamWriter {
    fn release_inner(&self) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.tx = None;
        inner.abort_tx = None;
        inner.permit = None;
    }
}

impl Drop for StreamWriter {
    fn drop(&mut self) {
        let _ = self.stop_tx.send(true);
    }
}

#[napi]
impl StreamWriter {
    #[napi(getter)]
    pub fn closed(&self) -> bool {
        if self.cancelled.load(Acquire) || self.closed_by_js.load(Acquire) {
            return true;
        }
        let inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.tx.as_ref().is_none_or(mpsc::Sender::is_closed)
    }

    #[napi]
    pub fn try_write(&self, chunk: BufferSlice<'_>) -> u8 {
        if self.cancelled.load(Acquire) || self.closed_by_js.load(Acquire) {
            self.release_inner();
            return 2;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(tx) = &inner.tx else {
            return 2;
        };
        if tx.is_closed() {
            inner.tx = None;
            inner.abort_tx = None;
            inner.permit = None;
            return 2;
        }
        if chunk.is_empty() {
            return 0;
        }
        let status = match tx.try_reserve() {
            Ok(permit) => {
                permit.send(Bytes::copy_from_slice(&chunk));
                0
            }
            Err(mpsc::error::TrySendError::Full(_)) => 1,
            Err(mpsc::error::TrySendError::Closed(_)) => 2,
        };
        if status == 2 {
            inner.tx = None;
            inner.abort_tx = None;
            inner.permit = None;
        }
        status
    }

    #[napi]
    pub async fn ready(&self) -> bool {
        if self.cancelled.load(Acquire) || self.closed_by_js.load(Acquire) {
            return false;
        }
        let tx = {
            let inner = self
                .inner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            inner.tx.clone()
        };
        let Some(tx) = tx else {
            return false;
        };
        let mut stop_rx = self.stop_tx.subscribe();
        if *stop_rx.borrow_and_update() {
            return false;
        }
        tokio::select! {
            biased;
            _ = stop_rx.changed() => false,
            res = tx.reserve() => {
                res.is_ok() && !self.cancelled.load(Acquire) && !self.closed_by_js.load(Acquire)
            }
        }
    }

    #[napi]
    pub fn end(&self) {
        self.clean_eof.store(true, Release);
        self.closed_by_js.store(true, Release);
        let _ = self.stop_tx.send(true);
        self.release_inner();
    }

    #[napi]
    pub fn abort(&self) {
        self.closed_by_js.store(true, Release);
        let _ = self.stop_tx.send(true);
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        inner.tx = None;
        if let Some(abort_tx) = inner.abort_tx.take() {
            let _ = abort_tx.send(());
        }
        inner.permit = None;
    }
}

type StreamCloseFn = ThreadsafeFunction<i64, (), i64, Status, false, false>;

struct StreamingState {
    on_stream_close: Arc<StreamCloseFn>,
    stream_seq: AtomicU64,
    stream_channel_capacity: usize,
}

#[napi]
pub struct Reply {
    pending: Option<(oneshot::Sender<ServerResponse>, OwnedSemaphorePermit)>,
    stream_id: u64,
    streaming: Arc<StreamingState>,
}

impl fmt::Debug for Reply {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Reply")
            .field("stream_id", &self.stream_id)
            .field(
                "stream_channel_capacity",
                &self.streaming.stream_channel_capacity,
            )
            .field("pending", &self.pending.is_some())
            .finish_non_exhaustive()
    }
}

fn validate_status(status: u16) -> Result<StatusCode> {
    if !(200..=599).contains(&status) {
        return Err(Error::from_reason("invalid final response status"));
    }
    StatusCode::from_u16(status).map_err(js_error)
}

fn apply_headers(target: &mut HeaderMap, headers: Vec<Header>) -> Result<()> {
    for field in headers {
        let name: HeaderName = field.name.parse().map_err(js_error)?;
        if matches!(
            name,
            header::CONTENT_LENGTH
                | header::TRANSFER_ENCODING
                | header::CONNECTION
                | header::UPGRADE
                | header::TRAILER
        ) {
            return Err(Error::from_reason("HTTP framing is managed by Hyper"));
        }
        let value = HeaderValue::from_str(&field.value).map_err(js_error)?;
        target.try_append(name, value).map_err(js_error)?;
    }
    Ok(())
}

#[napi]
impl Reply {
    #[napi(getter)]
    pub fn cancelled(&self) -> bool {
        self.pending.as_ref().is_none_or(|(tx, _)| tx.is_closed())
    }

    #[napi]
    pub fn fail(&mut self) {
        self.pending.take();
    }

    #[napi]
    pub fn finish(
        &mut self,
        status: u16,
        headers: Vec<Header>,
        body: BufferSlice<'_>,
    ) -> Result<()> {
        let Some((tx, _permit)) = self.pending.take() else {
            return Ok(());
        };
        if tx.is_closed() {
            return Ok(());
        }
        let mut response = Response::new(Bytes::copy_from_slice(&body));
        *response.status_mut() = validate_status(status)?;
        apply_headers(response.headers_mut(), headers)?;
        let _ = tx.send(response.map(ResponseBody::Buffered));
        Ok(())
    }

    #[napi]
    pub fn start_stream(
        &mut self,
        status: u16,
        headers: Vec<Header>,
        content_length: Option<i64>,
    ) -> Result<Option<StreamWriter>> {
        if self.pending.as_ref().is_none_or(|(tx, _)| tx.is_closed()) {
            self.pending.take();
            return Ok(None);
        }
        let status = validate_status(status)?;
        let content_length = match content_length {
            Some(len) if len < 0 => return Err(Error::from_reason("invalid contentLength")),
            Some(len) => Some(u64::try_from(len).map_err(js_error)?),
            None => None,
        };
        let mut header_map = HeaderMap::new();
        apply_headers(&mut header_map, headers)?;
        let Some((tx, permit)) = self.pending.take() else {
            return Ok(None);
        };
        if tx.is_closed() {
            return Ok(None);
        }
        let (chunk_tx, chunk_rx) = mpsc::channel(self.streaming.stream_channel_capacity);
        let (abort_tx, abort_rx) = oneshot::channel();
        let clean_eof = Arc::new(AtomicBool::new(false));
        let closed_by_js = Arc::new(AtomicBool::new(false));
        let cancelled = Arc::new(AtomicBool::new(false));
        let (stop_tx, _) = watch::channel(false);
        let stop_tx = Arc::new(stop_tx);
        let stream_id = self.stream_id;
        let stream_id_i64 = i64::try_from(stream_id).unwrap_or(i64::MAX);
        let on_stream_close = self.streaming.on_stream_close.clone();
        let stop_tx_drop = stop_tx.clone();
        let on_close: Box<dyn FnOnce(StreamCloseReason) + Send + Sync> = Box::new(move |reason| {
            let _ = stop_tx_drop.send(true);
            let disconnected = reason == StreamCloseReason::ClientDisconnected;
            // Keep the close reason in the sign so the N-API callback stays single-argument.
            on_stream_close.call(
                if disconnected {
                    stream_id_i64
                } else {
                    -stream_id_i64
                },
                ThreadsafeFunctionCallMode::NonBlocking,
            );
        });
        let mut response = ServerResponse::new(ResponseBody::Stream(ResponseStream {
            rx: chunk_rx,
            abort_rx,
            clean_eof: clean_eof.clone(),
            closed_by_js: closed_by_js.clone(),
            cancelled: cancelled.clone(),
            content_length,
            on_close: Some(on_close),
        }));
        *response.status_mut() = status;
        *response.headers_mut() = header_map;
        if tx.send(response).is_err() {
            return Ok(None);
        }
        tracing::debug!(stream_id, ?content_length, "native stream writer opened");
        Ok(Some(StreamWriter {
            id: stream_id_i64,
            inner: StdMutex::new(StreamInner {
                tx: Some(chunk_tx),
                abort_tx: Some(abort_tx),
                permit: Some(permit),
            }),
            clean_eof,
            closed_by_js,
            cancelled,
            stop_tx,
        }))
    }
}

fn js_error(e: impl std::fmt::Display) -> Error {
    Error::from_reason(e.to_string())
}

const QUEUE_SIZE: usize = 128;
type DispatchArgs = FnArgs<(NativeRequest, Reply)>;
type Handler = ThreadsafeFunction<DispatchArgs, (), DispatchArgs, Status, false, false, QUEUE_SIZE>;

async fn dispatch(
    handler: Arc<Handler>,
    capacity: Arc<Semaphore>,
    queue: Option<Arc<Semaphore>>,
    streaming: Arc<StreamingState>,
    req: Request,
) -> std::result::Result<ServerResponse, DispatchError> {
    // Keep JS work bounded even when the HTTP future is already gone.
    let permit = capacity
        .try_acquire_owned()
        .map_err(|_| DispatchError::Busy)?;
    // Wait within the HTTP deadline and both capacity limits, before copying the body.
    let slot = match &queue {
        Some(queue) => Some(queue.acquire().await.map_err(|_| DispatchError::Busy)?),
        None => None,
    };
    let (tx, rx) = oneshot::channel();
    let stream_id = streaming.stream_seq.fetch_add(1, Relaxed) + 1;
    let request = NativeRequest {
        id: req.id.to_string(),
        http_version_major: if req.version == Version::HTTP_2 { 2 } else { 1 },
        method: req.method.to_string(),
        path: req.uri.path().to_owned(),
        query: req.uri.query().unwrap_or_default().to_owned(),
        route: req.route.pattern,
        params: req.route.params,
        headers: req
            .headers
            .iter()
            .map(|(name, value)| Header {
                name: name.to_string(),
                value: value.as_bytes().iter().copied().map(char::from).collect(),
            })
            .collect(),
        body: req.body.to_vec().into(),
    };
    let reply = Reply {
        pending: Some((tx, permit)),
        stream_id,
        streaming,
    };
    handler
        .call_async_catch((request, reply).into())
        .await
        .map_err(|e| {
            if e.status == Status::QueueFull {
                DispatchError::Busy
            } else {
                DispatchError::Handler
            }
        })?;
    drop(slot);
    rx.await.map_err(|_| DispatchError::Handler)
}

#[napi(object)]
#[derive(Debug)]
pub struct LatencyBucket {
    pub le: f64,
    pub count: i64,
}

#[napi(object)]
#[derive(Debug)]
pub struct RuntimeMetrics {
    pub edge_short_circuits: Option<HashMap<String, i64>>,
    pub connections: i64,
    pub requests: i64,
    pub active: i64,
    pub callbacks: i64,
    pub rejected: i64,
    pub timed_out: i64,
    pub failed: i64,
    pub active_connections: i64,
    pub active_requests: i64,
    pub active_streams: i64,
    pub total_requests: i64,
    #[napi(js_name = "totalResponses2xx")]
    pub total_responses_2xx: i64,
    #[napi(js_name = "totalResponses3xx")]
    pub total_responses_3xx: i64,
    #[napi(js_name = "totalResponses4xx")]
    pub total_responses_4xx: i64,
    #[napi(js_name = "totalResponses5xx")]
    pub total_responses_5xx: i64,
    pub total_errors: i64,
    pub total_timeouts: i64,
    pub total_rejected_overload: i64,
    pub total_stream_disconnects: i64,
    pub request_duration_count: i64,
    pub request_duration_sum_seconds: f64,
    pub request_duration_buckets: Vec<LatencyBucket>,
}

fn to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[napi]
#[derive(Debug)]
pub struct RunningServer {
    server: Mutex<Option<Server>>,
    metrics: Arc<Metrics>,
    capacity: Arc<Semaphore>,
    limit: usize,
    #[napi(readonly)]
    pub host: String,
    #[napi(readonly)]
    pub port: u16,
}

#[napi]
impl RunningServer {
    #[napi]
    pub async fn stop(&self) -> Result<()> {
        let mut server = self.server.lock().await;
        if let Some(server) = server.take() {
            server.stop().await.map_err(js_error)?;
        }
        Ok(())
    }

    #[napi]
    pub fn metrics(&self) -> RuntimeMetrics {
        let m = &self.metrics;
        let connections = to_i64(m.connections.load(Relaxed));
        let requests = to_i64(m.requests.load(Relaxed));
        let active = to_i64(m.active.load(Relaxed));
        let active_streams = to_i64(m.active_streams.load(Relaxed));
        let callbacks = i64::try_from(self.limit.saturating_sub(self.capacity.available_permits()))
            .unwrap_or(i64::MAX);
        let rejected = to_i64(m.rejected.load(Relaxed));
        let rejected_overload = to_i64(m.rejected_overload.load(Relaxed));
        let timed_out = to_i64(m.timed_out.load(Relaxed));
        let failed = to_i64(m.failed.load(Relaxed));
        let (dur_count, dur_sum, dur_buckets) = m.latency_snapshot();
        RuntimeMetrics {
            edge_short_circuits: (!m.edge_short_circuits.is_empty()).then(|| {
                m.edge_short_circuits
                    .iter()
                    .map(|(name, counter)| (name.to_string(), to_i64(counter.load(Relaxed))))
                    .collect()
            }),
            connections,
            requests,
            active,
            callbacks,
            rejected,
            timed_out,
            failed,
            active_connections: connections,
            active_requests: active,
            active_streams,
            total_requests: requests,
            total_responses_2xx: to_i64(m.responses_2xx.load(Relaxed)),
            total_responses_3xx: to_i64(m.responses_3xx.load(Relaxed)),
            total_responses_4xx: to_i64(m.responses_4xx.load(Relaxed)),
            total_responses_5xx: to_i64(m.responses_5xx.load(Relaxed)),
            total_errors: failed,
            total_timeouts: timed_out,
            total_rejected_overload: rejected_overload,
            total_stream_disconnects: to_i64(m.stream_disconnects.load(Relaxed)),
            request_duration_count: to_i64(dur_count),
            request_duration_sum_seconds: dur_sum,
            request_duration_buckets: dur_buckets
                .into_iter()
                .map(|(le, count)| LatencyBucket {
                    le,
                    count: to_i64(count),
                })
                .collect(),
        }
    }
}

#[napi]
pub async fn listen(
    host: String,
    port: u16,
    options: Options,
    routes: Vec<Route>,
    #[napi(ts_arg_type = "(request: NativeRequest, reply: Reply) => void")] handler: Handler,
    #[napi(ts_arg_type = "(streamId: number) => void")] on_stream_close: StreamCloseFn,
) -> Result<RunningServer> {
    let address = (host.parse::<std::net::IpAddr>().map_err(js_error)?, port).into();
    let mut router = Router::default();
    if options.dispatch_unmatched == Some(true) {
        router.dispatch_unmatched();
    }
    let edge = options.edge.unwrap_or_default();
    let mut rate = RateLimitLayer::default();
    if let Some(limit) = edge.rate_limit {
        rate.register(None, limit.capacity, limit.refill_per_second)
            .map_err(js_error)?;
    }
    for route in routes {
        let method: http::Method = route.method.parse().map_err(js_error)?;
        let policy = route.edge.unwrap_or_default();
        if policy.auth == Some(true) && edge.jwt.is_none() {
            return Err(js_error("Protected route requires edge.jwt"));
        }
        if policy.cache_ttl_ms.is_some() && (edge.cache.is_none() || policy.cache_ttl_ms == Some(0))
        {
            return Err(js_error(
                "Route caching requires edge.cache and a positive cacheTtlMs",
            ));
        }
        let meta = RouteMeta {
            auth: policy.auth,
            rate_limit: policy.rate_limit.as_ref().map(|_| true),
            cache_ttl_ms: policy.cache_ttl_ms.map(u64::from),
            ..RouteMeta::default()
        };
        router
            .register_with_meta(method.clone(), &route.path, meta)
            .map_err(js_error)?;
        if let Some(limit) = policy.rate_limit {
            rate.register(
                Some((method, route.path)),
                limit.capacity,
                limit.refill_per_second,
            )
            .map_err(js_error)?;
        }
    }
    let mut pipeline = EdgePipeline::default();
    if !rate.is_empty() {
        pipeline.push("rate_limit", rate);
    }
    if let Some(jwt) = edge.jwt {
        pipeline.push(
            "jwt",
            JwtAuthLayer::new(
                &jwt.algorithm,
                jwt.key.as_bytes(),
                &jwt.issuer,
                &jwt.audience,
            )
            .map_err(js_error)?,
        );
    }
    if let Some(cache) = edge.cache {
        pipeline.push(
            "cache",
            ResponseCacheLayer::new(cache.max_bytes as usize).map_err(js_error)?,
        );
    }
    let mut limits = Limits::default();
    if let Some(value) = options.max_connections {
        limits.max_connections = value as usize;
    }
    if let Some(value) = options.max_concurrent_requests {
        limits.max_concurrent_requests = value as usize;
    }
    if let Some(value) = options.max_body_bytes {
        limits.max_body_bytes = value as usize;
    }
    if let Some(value) = options.request_timeout_ms {
        limits.request_timeout = Duration::from_millis(value.into());
    }
    if let Some(value) = options.shutdown_timeout_ms {
        limits.shutdown_timeout = Duration::from_millis(value.into());
    }
    if let Some(value) = options.stream_channel_capacity {
        limits.stream_channel_capacity = value as usize;
    }
    limits.max_concurrent_streams = options.max_concurrent_streams;

    let mut request_id = RequestIdConfig::default();
    if let Some(enabled) = options.request_id_enabled {
        request_id.enabled = enabled;
        if !enabled {
            request_id.trust_incoming = false;
            request_id.echo = false;
        }
    }
    if let Some(header_name) = options.request_id_header {
        let lower = header_name.to_ascii_lowercase();
        request_id.header = lower.parse().map_err(js_error)?;
    }
    if let Some(trust) = options.request_id_trust_incoming {
        request_id.trust_incoming = trust;
    }
    if let Some(echo) = options.request_id_echo {
        request_id.echo = echo;
    }

    let config = ServerConfig {
        limits,
        request_id,
        latency_metrics: options.latency_metrics.unwrap_or(true),
        compression: options
            .compression_enabled
            .unwrap_or(false)
            .then(|| CompressionConfig {
                encodings: [
                    (
                        options.compression_gzip.unwrap_or(true),
                        CompressionEncoding::Gzip,
                    ),
                    (
                        options.compression_brotli.unwrap_or(true),
                        CompressionEncoding::Brotli,
                    ),
                    (
                        options.compression_zstd.unwrap_or(true),
                        CompressionEncoding::Zstd,
                    ),
                ]
                .into_iter()
                .filter_map(|(enabled, encoding)| enabled.then_some(encoding))
                .collect(),
                threshold: options.compression_threshold.unwrap_or(1024) as usize,
                level: options.compression_level.unwrap_or(5),
            }),
    };
    config.validate().map_err(js_error)?;

    let tls = match (options.tls_cert, options.tls_key) {
        (Some(cert), Some(key)) => Some(TlsConfig::from_pem(&cert, &key).map_err(js_error)?),
        (None, None) => None,
        _ => return Err(Error::from_reason("Both tls.cert and tls.key are required")),
    };
    let capacity = Arc::new(Semaphore::new(limits.max_concurrent_requests));
    let permits = capacity.clone();
    let queue =
        (limits.max_concurrent_requests > QUEUE_SIZE).then(|| Arc::new(Semaphore::new(QUEUE_SIZE)));
    let handler = Arc::new(handler);
    let streaming = Arc::new(StreamingState {
        on_stream_close: Arc::new(on_stream_close),
        stream_seq: AtomicU64::new(0),
        stream_channel_capacity: limits.stream_channel_capacity,
    });
    let server = Server::bind_with_pipeline(address, config, tls, router, pipeline, move |req| {
        dispatch(
            handler.clone(),
            capacity.clone(),
            queue.clone(),
            streaming.clone(),
            req,
        )
    })
    .await
    .map_err(js_error)?;
    Ok(RunningServer {
        host: server.address.ip().to_string(),
        port: server.address.port(),
        metrics: server.metrics.clone(),
        capacity: permits,
        limit: limits.max_concurrent_requests,
        server: Mutex::new(Some(server)),
    })
}
