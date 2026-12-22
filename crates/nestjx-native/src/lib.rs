extern crate self as nestjx_native;

pub mod app;
pub mod error;
pub mod extract;
pub mod openapi;
pub mod response;

use std::{fmt, pin::Pin, sync::Arc};

pub use http;
pub use nestjx_core as core;
pub use nestjx_di as di;
pub use nestjx_edge as edge;
pub use nestjx_http::TlsConfig;
pub use nestjx_macros::{
    OpenApiSchema, controller, delete, edge, get, head, header, http_code, injectable, module,
    openapi, patch, post, put,
};
pub use serde_json;

pub use app::{
    CacheConfig, JwtAlgorithm, JwtConfig, NestJxApp, RateLimitConfig, RunningApp, manual_route,
    normalize_route_path,
};
pub use error::{AppError, ErrorMessage, HttpError};
pub use extract::{AuthClaims, FromRequest, FromRequestParts, Path, Query, Validate};
pub use nestjx_core::{
    CompressionConfig, CompressionEncoding, HttpRequest, Limits, Metrics, RequestIdConfig,
    Response, RouteMeta, ServerConfig,
};
pub use openapi::{OpenApiConfig, OpenApiSchema, OperationMeta};
pub use response::{Html, IntoResponse, Json};

/// Convenience imports for NestJX native applications.
pub mod prelude {
    pub use crate::{
        AppError, AuthClaims, CacheConfig, CompressionConfig, CompressionEncoding, Controller,
        FromRequest, FromRequestParts, Html, HttpError, HttpRequest, IntoResponse, Json,
        JwtAlgorithm, JwtConfig, Limits, NestJxApp, OpenApiConfig, OpenApiSchema, Path, Query,
        RateLimitConfig, Response, RunningApp, ServerConfig, TlsConfig, Validate, controller,
        delete, edge, get, head, header, http_code, injectable, module, openapi, patch, post, put,
    };
    pub use http::StatusCode;
    pub use nestjx_di::{AppContainer, ContainerBuilder, Dependency, DiError, Injectable, Module};
    pub use std::sync::Arc;
}

/// Per-route rate-limiting policy.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum RouteRateLimit {
    /// Inherit global rate-limit configuration (if any).
    #[default]
    Inherit,
    /// Disable rate limiting for this route.
    Disabled,
    /// Apply a dedicated per-route token bucket.
    Custom(RateLimitConfig),
}

/// Per-route `nestjx-edge` policy metadata attached to a [`RouteSpec`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RouteEdgePolicy {
    pub auth: Option<bool>,
    pub rate_limit: RouteRateLimit,
    pub cache_ttl_ms: Option<u64>,
    pub compression: Option<bool>,
}

type BoxFutureResponse = Pin<Box<dyn Future<Output = Response> + Send>>;
type RouteHandlerFn = dyn Fn(HttpRequest) -> BoxFutureResponse + Send + Sync;

/// Type-erased async route handler stored in the native dispatch table.
pub struct RouteHandler {
    inner: Box<RouteHandlerFn>,
}

impl fmt::Debug for RouteHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RouteHandler").finish_non_exhaustive()
    }
}

impl RouteHandler {
    /// Wraps an async request handler closure.
    #[must_use]
    pub fn new<F>(handler: F) -> Self
    where
        F: Fn(HttpRequest) -> BoxFutureResponse + Send + Sync + 'static,
    {
        Self {
            inner: Box::new(handler),
        }
    }

    /// Invokes the underlying handler future.
    pub fn call(&self, req: HttpRequest) -> BoxFutureResponse {
        (self.inner)(req)
    }
}

/// Route specification emitted by a [`Controller`].
#[derive(Debug)]
pub struct RouteSpec {
    pub method: http::Method,
    pub path: String,
    pub edge: RouteEdgePolicy,
    pub openapi: OperationMeta,
    pub handler: RouteHandler,
}

/// HTTP controller trait implemented automatically by `#[controller("/prefix")]`.
pub trait Controller: nestjx_di::Injectable {
    #[must_use]
    fn prefix() -> &'static str {
        ""
    }

    fn routes(self: Arc<Self>) -> Vec<RouteSpec>;
}

type ControllerRoutesFn =
    fn(&nestjx_di::AppContainer) -> Result<(&'static str, Vec<RouteSpec>), nestjx_di::DiError>;

pub(crate) struct ControllerRegistration {
    pub(crate) collect: ControllerRoutesFn,
}

/// Registers a [`Controller`] as an injectable provider and attaches its route collector
/// to the DI container builder.
pub fn register_controller<C: Controller>(builder: &mut nestjx_di::ContainerBuilder) {
    builder.register_provider::<C>();
    builder.register_extension(ControllerRegistration {
        collect: |container| {
            let controller = container.resolve::<C>()?;
            Ok((C::prefix(), controller.routes()))
        },
    });
}
