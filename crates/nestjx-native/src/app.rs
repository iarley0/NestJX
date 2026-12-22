use std::{collections::HashMap, fmt, net::SocketAddr, sync::Arc};

use bytes::Bytes;
use http::{HeaderValue, Method, StatusCode, header};
use nestjx_core::{
    CompressionConfig, DispatchError, Limits, Metrics, Request, Response, RouteMeta, ServerConfig,
};
use nestjx_di::{AppContainer, Module};
use nestjx_edge::{EdgeLayer, EdgePipeline, JwtAuthLayer, RateLimitLayer, ResponseCacheLayer};
use nestjx_http::{Server, TlsConfig};
use nestjx_router::Router;

use crate::{
    ControllerRegistration, RouteHandler, RouteRateLimit, RouteSpec,
    error::{AppError, HttpError},
    openapi::{
        DocumentedRoute, JwtMode, OpenApiConfig, OperationMeta, build_openapi_document,
        swagger_ui_html,
    },
    response::IntoResponse,
};

/// Supported JWT verification algorithms for `nestjx-edge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JwtAlgorithm {
    Hs256,
    Rs256,
    EdDsa,
}

impl JwtAlgorithm {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hs256 => "HS256",
            Self::Rs256 => "RS256",
            Self::EdDsa => "EdDSA",
        }
    }
}

/// Configuration for the `nestjx-edge` JWT verification layer.
#[derive(Clone)]
pub struct JwtConfig {
    pub algorithm: JwtAlgorithm,
    pub key: Vec<u8>,
    pub issuer: String,
    pub audience: String,
}

impl fmt::Debug for JwtConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JwtConfig")
            .field("algorithm", &self.algorithm)
            .field("issuer", &self.issuer)
            .field("audience", &self.audience)
            .finish_non_exhaustive()
    }
}

impl JwtConfig {
    /// Creates an HS256 JWT configuration (requires a secret of at least 32 bytes).
    #[must_use]
    pub fn hs256(
        secret: impl Into<Vec<u8>>,
        issuer: impl Into<String>,
        audience: impl Into<String>,
    ) -> Self {
        Self {
            algorithm: JwtAlgorithm::Hs256,
            key: secret.into(),
            issuer: issuer.into(),
            audience: audience.into(),
        }
    }
}

/// Token-bucket rate limit configuration for global or per-route limits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitConfig {
    pub capacity: u32,
    pub refill_per_second: u32,
}

/// In-memory response cache configuration for `nestjx-edge`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CacheConfig {
    pub max_bytes: usize,
}

struct RegisteredRoute {
    controller_prefix: String,
    spec: RouteSpec,
}

/// Pure-Rust NestJX application builder combining `nestjx-di`, `nestjx-router`,
/// `nestjx-edge`, `nestjx-http`, and OpenAPI 3.1.0 docs.
pub struct NestJxApp {
    container: AppContainer,
    routes: Vec<RegisteredRoute>,
    global_prefix: String,
    server_config: ServerConfig,
    tls: Option<TlsConfig>,
    edge_jwt: Option<JwtConfig>,
    edge_rate_limit: Option<RateLimitConfig>,
    edge_cache: Option<CacheConfig>,
    custom_layers: Vec<(&'static str, Box<dyn EdgeLayer>)>,
    openapi: Option<OpenApiConfig>,
}

impl fmt::Debug for NestJxApp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NestJxApp")
            .field("container", &self.container)
            .field("routes", &self.routes.len())
            .field("global_prefix", &self.global_prefix)
            .field("server_config", &self.server_config)
            .field("has_tls", &self.tls.is_some())
            .field("has_jwt", &self.edge_jwt.is_some())
            .field("edge_rate_limit", &self.edge_rate_limit)
            .field("edge_cache", &self.edge_cache)
            .field("openapi", &self.openapi)
            .finish()
    }
}

impl NestJxApp {
    /// Bootstraps a new application from a root [`Module`], resolving its DI graph
    /// and collecting all controller routes.
    pub fn create<M: Module>() -> Result<Self, AppError> {
        let container = AppContainer::from_module::<M>()?;
        Self::from_container(container)
    }

    /// Bootstraps an application from a pre-built [`AppContainer`] (useful for test overrides).
    pub fn from_container(container: AppContainer) -> Result<Self, AppError> {
        let mut routes = Vec::new();
        for registration in container.extensions::<ControllerRegistration>() {
            let (prefix, controller_routes) = (registration.collect)(&container)?;
            for spec in controller_routes {
                routes.push(RegisteredRoute {
                    controller_prefix: prefix.to_owned(),
                    spec,
                });
            }
        }
        Ok(Self {
            container,
            routes,
            global_prefix: String::new(),
            server_config: ServerConfig::default(),
            tls: None,
            edge_jwt: None,
            edge_rate_limit: None,
            edge_cache: None,
            custom_layers: Vec::new(),
            openapi: Some(OpenApiConfig::default()),
        })
    }

    /// Returns a reference to the resolved DI container.
    #[must_use]
    pub fn container(&self) -> &AppContainer {
        &self.container
    }

    /// Sets a global path prefix applied to all controller routes (e.g. `"/api"`).
    #[must_use]
    pub fn global_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.global_prefix = prefix.into();
        self
    }

    /// Replaces the underlying `nestjx-core` [`ServerConfig`].
    #[must_use]
    pub fn server_config(mut self, config: ServerConfig) -> Self {
        self.server_config = config;
        self
    }

    /// Configures connection, concurrency, body size, and timeout [`Limits`].
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Self {
        self.server_config.limits = limits;
        self
    }

    /// Enables response compression (`gzip`, `br`, `zstd`) in `nestjx-http`.
    #[must_use]
    pub fn compression(mut self, config: CompressionConfig) -> Self {
        self.server_config.compression = Some(config);
        self
    }

    /// Configures TLS for HTTPS / HTTP/2.
    #[must_use]
    pub fn tls(mut self, tls: TlsConfig) -> Self {
        self.tls = Some(tls);
        self
    }

    /// Configures `nestjx-edge` JWT verification.
    #[must_use]
    pub fn edge_jwt(mut self, config: JwtConfig) -> Self {
        self.edge_jwt = Some(config);
        self
    }

    /// Configures a global `nestjx-edge` token-bucket rate limit.
    #[must_use]
    pub fn edge_rate_limit(mut self, config: RateLimitConfig) -> Self {
        self.edge_rate_limit = Some(config);
        self
    }

    /// Configures `nestjx-edge` in-memory response caching.
    #[must_use]
    pub fn edge_cache(mut self, config: CacheConfig) -> Self {
        self.edge_cache = Some(config);
        self
    }

    /// Appends a custom [`EdgeLayer`] to the `nestjx-edge` pipeline.
    #[must_use]
    pub fn edge_layer(mut self, name: &'static str, layer: impl EdgeLayer + 'static) -> Self {
        self.custom_layers.push((name, Box::new(layer)));
        self
    }

    /// Customizes OpenAPI 3.1.0 and Swagger UI metadata.
    #[must_use]
    pub fn openapi(mut self, config: OpenApiConfig) -> Self {
        self.openapi = Some(config);
        self
    }

    /// Disables the built-in `/docs` and `/docs/openapi.json` routes.
    #[must_use]
    pub fn disable_openapi(mut self) -> Self {
        self.openapi = None;
        self
    }

    /// Registers an additional standalone route outside a controller.
    #[must_use]
    pub fn route(mut self, spec: RouteSpec) -> Self {
        self.routes.push(RegisteredRoute {
            controller_prefix: String::new(),
            spec,
        });
        self
    }

    /// Builds the OpenAPI 3.1.0 JSON document for the currently configured routes.
    pub fn openapi_document(&self) -> Result<serde_json::Value, AppError> {
        let config = self
            .openapi
            .as_ref()
            .ok_or_else(|| AppError::Config("OpenAPI is disabled".to_owned()))?;
        let mut normalized = Vec::with_capacity(self.routes.len());
        for entry in &self.routes {
            let path = normalize_route_path(
                &self.global_prefix,
                &entry.controller_prefix,
                &entry.spec.path,
            )?;
            normalized.push((path, &entry.spec));
        }
        let documented: Vec<DocumentedRoute<'_>> = normalized
            .iter()
            .map(|(path, spec)| DocumentedRoute {
                method: &spec.method,
                path: path.as_str(),
                auth_override: spec.edge.auth,
                openapi: &spec.openapi,
            })
            .collect();
        let jwt_mode = if self.edge_jwt.is_some() {
            JwtMode::Enabled
        } else {
            JwtMode::Disabled
        };
        Ok(build_openapi_document(config, &documented, jwt_mode))
    }

    /// Validates routes and edge policies, binds the native `nestjx-http` server,
    /// and starts serving requests.
    pub async fn listen(self, address: SocketAddr) -> Result<RunningApp, AppError> {
        let mut router = Router::default();
        let mut handlers: HashMap<(Method, String), RouteHandler> = HashMap::new();
        let mut rate = RateLimitLayer::default();

        if let Some(limit) = self.edge_rate_limit {
            rate.register(None, limit.capacity, limit.refill_per_second)
                .map_err(|msg| AppError::Config(msg.to_owned()))?;
        }

        let mut normalized_routes: Vec<(String, RouteSpec)> = Vec::with_capacity(self.routes.len());

        for entry in self.routes {
            let full_path = normalize_route_path(
                &self.global_prefix,
                &entry.controller_prefix,
                &entry.spec.path,
            )?;
            let policy = &entry.spec.edge;
            if policy.auth == Some(true) && self.edge_jwt.is_none() {
                return Err(AppError::Config(format!(
                    "Protected route {} {} requires edge JWT configuration",
                    entry.spec.method, full_path
                )));
            }
            if policy.cache_ttl_ms.is_some()
                && (self.edge_cache.is_none() || policy.cache_ttl_ms == Some(0))
            {
                return Err(AppError::Config(format!(
                    "Cached route {} {} requires edge cache configuration and a positive cache_ttl_ms",
                    entry.spec.method, full_path
                )));
            }

            let rate_limit_meta = match policy.rate_limit {
                RouteRateLimit::Inherit => None,
                RouteRateLimit::Disabled => Some(false),
                RouteRateLimit::Custom(limit) => {
                    rate.register(
                        Some((entry.spec.method.clone(), full_path.clone())),
                        limit.capacity,
                        limit.refill_per_second,
                    )
                    .map_err(|msg| AppError::Config(msg.to_owned()))?;
                    Some(true)
                }
            };

            let meta = RouteMeta {
                auth: policy.auth,
                rate_limit: rate_limit_meta,
                cache_ttl_ms: policy.cache_ttl_ms,
                compression: policy.compression,
            };

            router.register_with_meta(entry.spec.method.clone(), &full_path, meta)?;
            normalized_routes.push((full_path, entry.spec));
        }

        if let Some(openapi_config) = &self.openapi {
            let spec_path = normalize_route_path("", "", &openapi_config.spec_path)?;
            let docs_path = normalize_route_path("", "", &openapi_config.docs_path)?;
            let documented: Vec<DocumentedRoute<'_>> = normalized_routes
                .iter()
                .map(|(path, spec)| DocumentedRoute {
                    method: &spec.method,
                    path: path.as_str(),
                    auth_override: spec.edge.auth,
                    openapi: &spec.openapi,
                })
                .collect();
            let jwt_mode = if self.edge_jwt.is_some() {
                JwtMode::Enabled
            } else {
                JwtMode::Disabled
            };
            let doc = build_openapi_document(openapi_config, &documented, jwt_mode);
            let spec_bytes =
                Bytes::from(serde_json::to_vec(&doc).map_err(|err| {
                    AppError::Config(format!("OpenAPI serialization failed: {err}"))
                })?);
            let html_bytes = Bytes::from(swagger_ui_html(&openapi_config.title, &spec_path));

            let public_meta = RouteMeta {
                auth: Some(false),
                rate_limit: Some(false),
                cache_ttl_ms: None,
                compression: None,
            };

            router.register_with_meta(Method::GET, &spec_path, public_meta)?;
            router.register_with_meta(Method::GET, &docs_path, public_meta)?;

            handlers.insert(
                (Method::GET, spec_path),
                RouteHandler::new(move |_req| {
                    let body = spec_bytes.clone();
                    Box::pin(async move {
                        let mut res = http::Response::new(body);
                        res.headers_mut().insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("application/json"),
                        );
                        res
                    })
                }),
            );
            handlers.insert(
                (Method::GET, docs_path),
                RouteHandler::new(move |_req| {
                    let body = html_bytes.clone();
                    Box::pin(async move {
                        let mut res = http::Response::new(body);
                        res.headers_mut().insert(
                            header::CONTENT_TYPE,
                            HeaderValue::from_static("text/html; charset=utf-8"),
                        );
                        res
                    })
                }),
            );
        }

        for (full_path, spec) in normalized_routes {
            handlers.insert((spec.method, full_path), spec.handler);
        }

        let mut pipeline = EdgePipeline::default();
        if !rate.is_empty() {
            pipeline.push("rate_limit", rate);
        }
        if let Some(jwt) = self.edge_jwt {
            let layer =
                JwtAuthLayer::new(jwt.algorithm.as_str(), &jwt.key, &jwt.issuer, &jwt.audience)
                    .map_err(|msg| AppError::Config(msg.to_owned()))?;
            pipeline.push("jwt", layer);
        }
        if let Some(cache) = self.edge_cache {
            let layer = ResponseCacheLayer::new(cache.max_bytes)
                .map_err(|msg| AppError::Config(msg.to_owned()))?;
            pipeline.push("cache", layer);
        }
        for (name, layer) in self.custom_layers {
            pipeline.push(name, BoxedEdgeLayer(layer));
        }

        let dispatch_table = Arc::new(handlers);
        let server = Server::bind_with_pipeline(
            address,
            self.server_config,
            self.tls,
            router,
            pipeline,
            move |req: Request| {
                let table = Arc::clone(&dispatch_table);
                async move {
                    let key = (req.method.clone(), req.route.pattern.clone());
                    let Some(handler) = table.get(&key) else {
                        return Ok::<Response, DispatchError>(
                            HttpError::new(StatusCode::NOT_FOUND, "Not Found").into_response(),
                        );
                    };
                    Ok(handler.call(req).await)
                }
            },
        )
        .await?;

        Ok(RunningApp {
            server,
            container: self.container,
        })
    }
}

struct BoxedEdgeLayer(Box<dyn EdgeLayer>);

impl EdgeLayer for BoxedEdgeLayer {
    fn on_request(
        &self,
        req: &mut nestjx_core::HttpRequest,
        meta: &RouteMeta,
    ) -> nestjx_edge::EdgeDecision {
        self.0.on_request(req, meta)
    }

    fn on_response(
        &self,
        req: &nestjx_core::HttpRequest,
        res: &mut nestjx_core::HttpResponse,
        meta: &RouteMeta,
    ) {
        self.0.on_response(req, res, meta);
    }
}

/// A live native NestJX HTTP server handle.
#[derive(Debug)]
pub struct RunningApp {
    server: Server,
    container: AppContainer,
}

impl RunningApp {
    /// Returns the bound local socket address (useful when binding port `0`).
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.server.address
    }

    /// Returns shared runtime metrics collected by `nestjx-http`.
    #[must_use]
    pub fn metrics(&self) -> Arc<Metrics> {
        Arc::clone(&self.server.metrics)
    }

    /// Returns a reference to the resolved DI container.
    #[must_use]
    pub fn container(&self) -> &AppContainer {
        &self.container
    }

    /// Gracefully shuts down the listener and drains active connections.
    pub async fn stop(self) -> Result<(), AppError> {
        self.server.stop().await?;
        Ok(())
    }
}

/// Joins global prefix, controller prefix, and method route path into a Matchit/OpenAPI
/// normalized pattern (leading `/`, `:param` -> `{param}`, no duplicate/trailing slashes).
pub fn normalize_route_path(
    global_prefix: &str,
    controller_prefix: &str,
    route_path: &str,
) -> Result<String, AppError> {
    let mut segments: Vec<String> = Vec::new();
    for part in [global_prefix, controller_prefix, route_path] {
        if part.contains(['?', '#']) {
            return Err(AppError::Config(format!(
                "route path must not contain query or fragment delimiters: '{part}'"
            )));
        }
        for raw_seg in part.split('/') {
            if raw_seg.is_empty() {
                continue;
            }
            if let Some(param) = raw_seg.strip_prefix(':') {
                if param.is_empty() {
                    return Err(AppError::Config(format!(
                        "empty parameter name in route segment '{raw_seg}'"
                    )));
                }
                segments.push(format!("{{{param}}}"));
            } else {
                segments.push(raw_seg.to_owned());
            }
        }
    }

    if segments.is_empty() {
        Ok("/".to_owned())
    } else {
        Ok(format!("/{}", segments.join("/")))
    }
}

/// Helper constructor for standalone manual routes.
#[must_use]
pub fn manual_route<F, Fut, R>(method: Method, path: impl Into<String>, handler: F) -> RouteSpec
where
    F: Fn(Request) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = R> + Send + 'static,
    R: IntoResponse,
{
    RouteSpec {
        method,
        path: path.into(),
        edge: crate::RouteEdgePolicy::default(),
        openapi: OperationMeta::default(),
        handler: RouteHandler::new(move |req| {
            let fut = handler(req);
            Box::pin(async move { fut.await.into_response() })
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_paths_and_translates_colon_params() {
        assert_eq!(normalize_route_path("", "", "").unwrap(), "/");
        assert_eq!(
            normalize_route_path("/api", "/items", "").unwrap(),
            "/api/items"
        );
        assert_eq!(
            normalize_route_path("api/", "/items/", ":id").unwrap(),
            "/api/items/{id}"
        );
        assert_eq!(
            normalize_route_path("/api", "items", "/:id/details").unwrap(),
            "/api/items/{id}/details"
        );
        assert_eq!(
            normalize_route_path("/api", "/items", "{id}").unwrap(),
            "/api/items/{id}"
        );
        assert!(normalize_route_path("/api", "/items", "bad?q=1").is_err());
        assert!(normalize_route_path("/api", "/items", "bad#frag").is_err());
        assert!(normalize_route_path("/api", "/items", ":").is_err());
    }
}
