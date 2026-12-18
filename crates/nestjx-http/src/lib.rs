use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

use bytes::Bytes;
use http::{
    StatusCode, Version,
    header::{AUTHORIZATION, CONNECTION, CONTENT_TYPE, HOST, HeaderValue},
    uri::Authority,
};
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::{
    body::{Body, Incoming},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use nestjx_core::{DispatchError, Error, Limits, Metrics, Request, Response};
use nestjx_router::Router;
use tokio::{
    net::TcpListener,
    sync::{Semaphore, watch},
    task::{JoinHandle, JoinSet},
    time::timeout,
};

#[derive(Debug)]
pub struct Server {
    pub address: SocketAddr,
    pub metrics: Arc<Metrics>,
    shutdown: watch::Sender<()>,
    task: JoinHandle<Result<(), Error>>,
}

impl Server {
    pub async fn bind<F, Fut>(
        address: SocketAddr,
        limits: Limits,
        router: Router,
        handler: F,
    ) -> Result<Self, Error>
    where
        F: Fn(Request) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Response, DispatchError>> + Send,
    {
        limits.validate()?;
        let listener = TcpListener::bind(address).await?;
        let address = listener.local_addr()?;
        let metrics = Arc::new(Metrics::default());
        let app = Arc::new(App {
            handler,
            router,
            limits,
            metrics: metrics.clone(),
            capacity: Semaphore::new(limits.max_concurrent_requests),
        });
        let (shutdown, mut stop) = watch::channel(());
        let task = tokio::spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                tokio::select! {
                    biased;
                    _ = stop.changed() => break,
                    Some(result) = connections.join_next(), if !connections.is_empty() => {
                        result.map_err(|e| Error::Task(e.to_string()))?;
                    }
                    accepted = listener.accept(), if connections.len() < limits.max_connections => {
                        let (socket, _) = accepted?;
                        let app = app.clone();
                        let mut stop = stop.clone();
                        connections.spawn(async move {
                            let _connection = Count::new(&app.metrics.connections);
                            let service = service_fn(|req| app.serve(req));
                            let conn = http1::Builder::new()
                                .timer(TokioTimer::new())
                                .max_header_size(16 * 1024)
                                .header_read_timeout(limits.request_timeout)
                                .keep_alive(true)
                                .serve_connection(TokioIo::new(socket), service);
                            tokio::pin!(conn);
                            tokio::select! {
                                _ = &mut conn => (),
                                _ = stop.changed() => {
                                    conn.as_mut().graceful_shutdown();
                                    // A peer that stops reading cannot hold shutdown open forever.
                                    let _ = timeout(limits.request_timeout, conn).await;
                                }
                            }
                        });
                    }
                }
            }
            drop(listener);
            while let Some(result) = connections.join_next().await {
                result.map_err(|e| Error::Task(e.to_string()))?;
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

struct App<F> {
    handler: F,
    router: Router,
    limits: Limits,
    metrics: Arc<Metrics>,
    capacity: Semaphore,
}

impl<F, Fut> App<F>
where
    F: Fn(Request) -> Fut,
    Fut: Future<Output = Result<Response, DispatchError>>,
{
    async fn serve(
        &self,
        req: http::Request<Incoming>,
    ) -> Result<http::Response<Full<Bytes>>, Infallible> {
        let id = self.metrics.requests.fetch_add(1, Relaxed) + 1;
        let result = timeout(self.limits.request_timeout, self.dispatch(id, req)).await;
        let mut response = match result.unwrap_or(Err(StatusCode::GATEWAY_TIMEOUT)) {
            Ok(response) => response,
            Err(status) => {
                let counter = match status {
                    StatusCode::GATEWAY_TIMEOUT => &self.metrics.timed_out,
                    StatusCode::INTERNAL_SERVER_ERROR => &self.metrics.failed,
                    _ => &self.metrics.rejected,
                };
                counter.fetch_add(1, Relaxed);
                let mut response = Response::new(Bytes::from_static(
                    status.canonical_reason().unwrap_or_default().as_bytes(),
                ));
                *response.status_mut() = status;
                // The request body may still be unread.
                response
                    .headers_mut()
                    .insert(CONNECTION, HeaderValue::from_static("close"));
                response
            }
        };
        response
            .headers_mut()
            .insert("x-request-id", HeaderValue::from(id));
        Ok(response.map(Full::new))
    }

    async fn dispatch(
        &self,
        id: u64,
        req: http::Request<Incoming>,
    ) -> Result<Response, StatusCode> {
        let _permit = self
            .capacity
            .try_acquire()
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?;
        let _active = Count::new(&self.metrics.active);
        let headers = req.headers();
        // These fields must not become comma-joined values at the JS boundary.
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
        } else if req.version() == Version::HTTP_11 {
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
        (self.handler)(Request {
            id,
            method: parts.method,
            uri: parts.uri,
            headers: parts.headers,
            route,
            body,
        })
        .await
        .map_err(|e| e.status())
    }
}
