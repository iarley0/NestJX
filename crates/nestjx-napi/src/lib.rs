use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering::Relaxed},
    time::Duration,
};

use bytes::Bytes;
use http::{HeaderName, HeaderValue, StatusCode, header};
use napi::{
    Error, Result, Status,
    bindgen_prelude::{Buffer, BufferSlice, FnArgs},
    threadsafe_function::ThreadsafeFunction,
};
use napi_derive::napi;
use nestjx_core::{DispatchError, Limits, Metrics, Request, Response};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, oneshot};

#[napi]
pub const BINDING_VERSION: u32 = 2;

#[napi(object)]
#[expect(
    missing_debug_implementations,
    reason = "contains TLS private key material"
)]
pub struct Options {
    pub dispatch_unmatched: Option<bool>,
    pub max_connections: Option<u32>,
    pub max_concurrent_requests: Option<u32>,
    pub max_body_bytes: Option<u32>,
    pub request_timeout_ms: Option<u32>,
    pub shutdown_timeout_ms: Option<u32>,
    pub max_concurrent_streams: Option<u32>,
    pub tls_cert: Option<Buffer>,
    pub tls_key: Option<Buffer>,
}

#[napi(object)]
#[derive(Debug)]
pub struct Route {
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
    pub method: String,
    pub path: String,
    pub query: String,
    pub route: String,
    pub params: HashMap<String, String>,
    pub headers: Vec<Header>,
    pub body: Buffer,
}

#[napi]
#[derive(Debug)]
pub struct Reply {
    pending: Option<(oneshot::Sender<Response>, OwnedSemaphorePermit)>,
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
        *response.status_mut() = StatusCode::from_u16(status).map_err(js_error)?;
        if !(200..=599).contains(&status) {
            return Err(Error::from_reason("invalid final response status"));
        }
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
            response
                .headers_mut()
                .try_append(name, value)
                .map_err(js_error)?;
        }
        let _ = tx.send(response);
        Ok(())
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
    req: Request,
) -> std::result::Result<Response, DispatchError> {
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
    let request = NativeRequest {
        id: req.id.to_string(),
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
pub struct RuntimeMetrics {
    pub connections: i64,
    pub requests: i64,
    pub active: i64,
    pub callbacks: i64,
    pub rejected: i64,
    pub timed_out: i64,
    pub failed: i64,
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
        RuntimeMetrics {
            connections: m.connections.load(Relaxed) as i64,
            requests: m.requests.load(Relaxed) as i64,
            active: m.active.load(Relaxed) as i64,
            callbacks: (self.limit - self.capacity.available_permits()) as i64,
            rejected: m.rejected.load(Relaxed) as i64,
            timed_out: m.timed_out.load(Relaxed) as i64,
            failed: m.failed.load(Relaxed) as i64,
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
) -> Result<RunningServer> {
    let address = (host.parse::<std::net::IpAddr>().map_err(js_error)?, port).into();
    let mut router = Router::default();
    if options.dispatch_unmatched == Some(true) {
        router.dispatch_unmatched();
    }
    for route in routes {
        router
            .register(route.method.parse().map_err(js_error)?, &route.path)
            .map_err(js_error)?;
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
    limits.max_concurrent_streams = options.max_concurrent_streams;
    limits.validate().map_err(js_error)?;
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
    let server = Server::bind_with_tls(address, limits, tls, router, move |req| {
        dispatch(handler.clone(), capacity.clone(), queue.clone(), req)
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
