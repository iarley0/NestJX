use std::{collections::HashMap, sync::atomic::AtomicU64, time::Duration};

use bytes::Bytes;
use http::{HeaderMap, Method, StatusCode, Uri};
use thiserror::Error;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub max_connections: usize,
    pub max_concurrent_requests: usize,
    pub max_body_bytes: usize,
    pub request_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub max_concurrent_streams: Option<u32>,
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
        {
            return Err(Error::InvalidLimits);
        }
        Ok(())
    }
}

#[derive(Debug, Error)]
pub enum Error {
    #[error("connection and request limits and timeout must be positive and within range")]
    InvalidLimits,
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

#[derive(Debug)]
pub struct RouteMatch {
    pub pattern: String,
    pub params: HashMap<String, String>,
}

#[derive(Debug)]
pub struct Request {
    pub id: u64,
    pub method: Method,
    pub uri: Uri,
    pub route: RouteMatch,
    pub headers: HeaderMap,
    pub body: Bytes,
}

pub type Response = http::Response<Bytes>;

#[derive(Debug, Default)]
pub struct Metrics {
    pub connections: AtomicU64,
    pub requests: AtomicU64,
    pub active: AtomicU64,
    pub rejected: AtomicU64,
    pub timed_out: AtomicU64,
    pub failed: AtomicU64,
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
}
