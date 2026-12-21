use std::{
    collections::{BTreeMap, HashMap},
    fmt,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::Duration,
};

use bytes::Bytes;
use http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, Uri, Version, header};
use thiserror::Error;

pub const DEFAULT_STREAM_CHANNEL_CAPACITY: usize = 16;
pub const MAX_REQUEST_ID_BYTES: usize = 128;

pub const LATENCY_BUCKET_SECONDS: [f64; 13] = [
    0.0005, 0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
];

const LATENCY_BUCKET_MICROS: [u64; 13] = [
    500, 1_000, 5_000, 10_000, 25_000, 50_000, 100_000, 250_000, 500_000, 1_000_000, 2_500_000,
    5_000_000, 10_000_000,
];

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_connections: usize,
    pub max_concurrent_requests: usize,
    pub max_body_bytes: usize,
    pub request_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub max_concurrent_streams: Option<u32>,
    pub stream_channel_capacity: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_connections: 1024,
            max_concurrent_requests: 128,
            max_body_bytes: 1024 * 1024,
            request_timeout: Duration::from_secs(30),
            shutdown_timeout: Duration::from_secs(30),
            max_concurrent_streams: None,
            stream_channel_capacity: DEFAULT_STREAM_CHANNEL_CAPACITY,
        }
    }
}

impl Limits {
    pub fn validate(&self) -> Result<(), Error> {
        if self.max_connections == 0
            || self.max_concurrent_requests == 0
            || self.max_concurrent_requests > tokio::sync::Semaphore::MAX_PERMITS
            || self.request_timeout.is_zero()
            || self.shutdown_timeout.is_zero()
            || self.max_concurrent_streams == Some(0)
            || self.stream_channel_capacity == 0
        {
            return Err(Error::InvalidLimits);
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct RequestIdConfig {
    pub enabled: bool,
    pub header: HeaderName,
    pub trust_incoming: bool,
    pub echo: bool,
}

impl Default for RequestIdConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            header: HeaderName::from_static("x-request-id"),
            trust_incoming: true,
            echo: true,
        }
    }
}

impl RequestIdConfig {
    pub fn validate(&self) -> Result<(), Error> {
        if matches!(
            self.header,
            header::CONTENT_LENGTH
                | header::TRANSFER_ENCODING
                | header::CONNECTION
                | header::UPGRADE
                | header::TRAILER
                | header::HOST
        ) {
            return Err(Error::InvalidConfig(format!(
                "requestId header cannot be HTTP framing header '{}'",
                self.header
            )));
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub limits: Limits,
    pub request_id: RequestIdConfig,
    pub latency_metrics: bool,
    pub compression: Option<CompressionConfig>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionEncoding {
    Gzip,
    Brotli,
    Zstd,
}

#[derive(Debug, Clone)]
pub struct CompressionConfig {
    pub encodings: Vec<CompressionEncoding>,
    pub threshold: usize,
    pub level: u32,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            request_id: RequestIdConfig::default(),
            latency_metrics: true,
            compression: None,
        }
    }
}

impl ServerConfig {
    pub fn validate(&self) -> Result<(), Error> {
        self.limits.validate()?;
        self.request_id.validate()?;
        if self.compression.as_ref().is_some_and(|compression| {
            compression.encodings.is_empty() || compression.threshold == 0 || compression.level > 11
        }) {
            return Err(Error::InvalidConfig(
                "compression requires at least one encoding, a positive threshold, and a level from 0 to 11".into(),
            ));
        }
        Ok(())
    }
}

pub fn is_safe_request_id(bytes: &[u8]) -> bool {
    !bytes.is_empty()
        && bytes.len() <= MAX_REQUEST_ID_BYTES
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':' | b'/'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestId {
    Generated(u64),
    Propagated(HeaderValue),
}

impl RequestId {
    pub fn to_header_value(&self) -> HeaderValue {
        match self {
            Self::Generated(id) => HeaderValue::from(*id),
            Self::Propagated(value) => value.clone(),
        }
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Generated(id) => write!(f, "{id}"),
            Self::Propagated(value) => match value.to_str() {
                Ok(text) => f.write_str(text),
                Err(_) => Ok(()),
            },
        }
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("connection and request limits and timeout must be positive and within range")]
    InvalidLimits,
    #[error("invalid server configuration: {0}")]
    InvalidConfig(String),
    #[error("TLS configuration: {0}")]
    Tls(String),
    #[error("invalid route: {0}")]
    Route(String),
    #[error("HTTP listener: {0}")]
    Io(#[from] std::io::Error),
    #[error("server task failed: {0}")]
    Task(String),
}

#[derive(Debug, Error)]
pub enum DispatchError {
    #[error("handler failed")]
    Handler,
    #[error("handler capacity exhausted")]
    Busy,
}

impl DispatchError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::Handler => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Busy => StatusCode::SERVICE_UNAVAILABLE,
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RouteMeta {
    pub auth: Option<bool>,
    pub rate_limit: Option<bool>,
    pub cache_ttl_ms: Option<u64>,
    pub compression: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct RouteMatch {
    pub pattern: String,
    pub params: HashMap<String, String>,
    pub meta: RouteMeta,
}

#[derive(Debug, Clone)]
pub struct Request {
    pub id: RequestId,
    pub version: Version,
    pub method: Method,
    pub uri: Uri,
    pub route: RouteMatch,
    pub headers: HeaderMap,
    pub body: Bytes,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StreamCloseReason {
    Completed,
    ClientDisconnected,
    Aborted,
}

pub struct ResponseStream {
    pub rx: tokio::sync::mpsc::Receiver<Bytes>,
    pub abort_rx: tokio::sync::oneshot::Receiver<()>,
    pub clean_eof: Arc<AtomicBool>,
    /// Set when the producer closes the stream. Field name retained for existing writers.
    pub closed_by_js: Arc<AtomicBool>,
    pub cancelled: Arc<AtomicBool>,
    pub content_length: Option<u64>,
    pub on_close: Option<Box<dyn FnOnce(StreamCloseReason) + Send + Sync>>,
}

impl fmt::Debug for ResponseStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseStream")
            .field("content_length", &self.content_length)
            .field("clean_eof", &self.clean_eof.load(Relaxed))
            .field("producer_closed", &self.closed_by_js.load(Relaxed))
            .field("cancelled", &self.cancelled.load(Relaxed))
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum ResponseBody {
    Buffered(Bytes),
    Stream(ResponseStream),
}

pub type Response = http::Response<Bytes>;
pub type ServerResponse = http::Response<ResponseBody>;
pub type HttpRequest = Request;
pub type HttpResponse = ServerResponse;

pub trait IntoServerResponse {
    fn into_server_response(self) -> ServerResponse;
}

impl IntoServerResponse for Response {
    fn into_server_response(self) -> ServerResponse {
        self.map(ResponseBody::Buffered)
    }
}

impl IntoServerResponse for ServerResponse {
    fn into_server_response(self) -> ServerResponse {
        self
    }
}

#[derive(Debug, Default)]
pub struct Metrics {
    pub connections: AtomicU64,
    pub requests: AtomicU64,
    pub active: AtomicU64,
    pub active_streams: AtomicU64,
    pub rejected: AtomicU64,
    pub rejected_overload: AtomicU64,
    pub timed_out: AtomicU64,
    pub failed: AtomicU64,
    pub responses_2xx: AtomicU64,
    pub responses_3xx: AtomicU64,
    pub responses_4xx: AtomicU64,
    pub responses_5xx: AtomicU64,
    pub stream_disconnects: AtomicU64,
    pub edge_short_circuits: BTreeMap<&'static str, AtomicU64>,
    pub latency_enabled: AtomicBool,
    pub latency_count: AtomicU64,
    pub latency_sum_micros: AtomicU64,
    pub latency_buckets: [AtomicU64; 13],
    pub latency_overflow: AtomicU64,
}

impl Metrics {
    pub fn edge_prometheus(&self) -> String {
        use std::fmt::Write;
        let mut text = String::from("# TYPE nestjx_edge_short_circuit_total counter\n");
        for (layer, count) in &self.edge_short_circuits {
            let label = layer
                .replace('\\', "\\\\")
                .replace('"', "\\\"")
                .replace('\n', "\\n");
            let _ = writeln!(
                text,
                "nestjx_edge_short_circuit_total{{layer=\"{label}\"}} {}",
                count.load(Relaxed)
            );
        }
        text
    }

    pub fn record_status(&self, status: StatusCode) {
        match status.as_u16() {
            200..=299 => self.responses_2xx.fetch_add(1, Relaxed),
            300..=399 => self.responses_3xx.fetch_add(1, Relaxed),
            400..=499 => self.responses_4xx.fetch_add(1, Relaxed),
            500..=599 => self.responses_5xx.fetch_add(1, Relaxed),
            _ => 0,
        };
    }

    pub fn record_latency(&self, duration: Duration) {
        if !self.latency_enabled.load(Relaxed) {
            return;
        }
        let micros = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        self.latency_count.fetch_add(1, Relaxed);
        self.latency_sum_micros.fetch_add(micros, Relaxed);
        let idx = LATENCY_BUCKET_MICROS.partition_point(|&bound| bound < micros);
        if let Some(bucket) = self.latency_buckets.get(idx) {
            bucket.fetch_add(1, Relaxed);
        } else {
            self.latency_overflow.fetch_add(1, Relaxed);
        }
    }

    pub fn latency_snapshot(&self) -> (u64, f64, Vec<(f64, u64)>) {
        if !self.latency_enabled.load(Relaxed) {
            return (0, 0.0, Vec::new());
        }
        let mut cumulative = 0u64;
        let mut buckets = Vec::with_capacity(LATENCY_BUCKET_SECONDS.len());
        for (idx, &le) in LATENCY_BUCKET_SECONDS.iter().enumerate() {
            cumulative = cumulative.saturating_add(self.latency_buckets[idx].load(Relaxed));
            buckets.push((le, cumulative));
        }
        let total = cumulative.saturating_add(self.latency_overflow.load(Relaxed));
        #[expect(
            clippy::cast_precision_loss,
            reason = "Prometheus duration sum is exported as f64 seconds"
        )]
        let sum_seconds = (self.latency_sum_micros.load(Relaxed) as f64) / 1_000_000.0;
        (total, sum_seconds, buckets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_invalid_limits_but_allow_empty_bodies_only() {
        let mut limits = Limits {
            max_body_bytes: 0,
            ..Limits::default()
        };
        assert!(limits.validate().is_ok());
        limits.max_concurrent_streams = Some(0);
        assert!(limits.validate().is_err());
        limits.max_concurrent_streams = Some(1);
        limits.stream_channel_capacity = 0;
        assert!(limits.validate().is_err());
        limits.stream_channel_capacity = 16;
        limits.shutdown_timeout = Duration::ZERO;
        assert!(limits.validate().is_err());
        limits.shutdown_timeout = Duration::from_secs(1);
        limits.max_concurrent_requests = usize::MAX;
        assert!(limits.validate().is_err());
        limits.max_concurrent_requests = 0;
        assert!(limits.validate().is_err());
        limits = Limits {
            request_timeout: Duration::ZERO,
            ..Limits::default()
        };
        assert!(limits.validate().is_err());
        limits = Limits {
            max_connections: 0,
            ..Limits::default()
        };
        assert!(limits.validate().is_err());
    }

    #[test]
    fn validates_request_ids_and_config() {
        assert!(is_safe_request_id(b"req-123_abc.45:6/7"));
        assert!(!is_safe_request_id(b""));
        assert!(!is_safe_request_id(b"bad\r\nid"));
        assert!(!is_safe_request_id(b"bad space"));
        assert!(!is_safe_request_id(&[b'a'; MAX_REQUEST_ID_BYTES + 1]));

        let mut cfg = ServerConfig::default();
        assert!(cfg.validate().is_ok());
        cfg.request_id.header = header::CONTENT_LENGTH;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn records_cumulative_latency_buckets() {
        let metrics = Metrics::default();
        metrics.latency_enabled.store(true, Relaxed);
        metrics.record_latency(Duration::from_micros(500));
        metrics.record_latency(Duration::from_micros(501));
        metrics.record_latency(Duration::from_secs(12));
        let (count, sum, buckets) = metrics.latency_snapshot();
        assert_eq!(count, 3);
        assert!(sum > 12.0 && sum < 12.01);
        assert_eq!(buckets[0], (0.0005, 1));
        assert_eq!(buckets[1], (0.001, 2));
        assert_eq!(buckets.last().copied(), Some((10.0, 2)));
    }
}
