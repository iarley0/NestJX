use std::{
    collections::BTreeMap,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

use nestjx_native::{Metrics, prelude::*};
use serde::{Deserialize, Serialize};

/// HS256 JWT secret matching `benchmarks/cost-efficiency/server.mts`.
pub const JWT_SECRET: &str = "nestjx-cost-benchmark-local-secret";
/// JWT issuer matching `benchmarks/cost-efficiency/server.mts`.
pub const JWT_ISSUER: &str = "benchmark";
/// JWT audience matching `benchmarks/cost-efficiency/server.mts`.
pub const JWT_AUDIENCE: &str = "catalog";
/// Global token-bucket capacity and refill rate matching `server.mts`.
pub const RATE_LIMIT_CAPACITY: u32 = 100_000;
/// Response cache max bytes matching `server.mts`.
pub const CACHE_MAX_BYTES: usize = 1_048_576;
/// Default compression level matching `server.mts`.
pub const DEFAULT_COMPRESSION_LEVEL: u32 = 5;

/// Edge workload mode for the benchmark server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EdgeMode {
    #[default]
    Disabled,
    Enabled,
}

/// Compression mode for the benchmark server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompressionMode {
    #[default]
    Disabled,
    Enabled {
        level: u32,
    },
}

/// Runtime configuration parsed from benchmark environment variables.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BenchConfig {
    pub edge: EdgeMode,
    pub compression: CompressionMode,
}

impl BenchConfig {
    #[must_use]
    pub fn from_env() -> Self {
        let edge = match std::env::var("BENCH_EDGE").as_deref() {
            Ok("1") => EdgeMode::Enabled,
            _ => EdgeMode::Disabled,
        };
        let level = std::env::var("BENCH_COMPRESSION_LEVEL")
            .ok()
            .and_then(|v| v.parse::<u32>().ok())
            .unwrap_or(DEFAULT_COMPRESSION_LEVEL);
        let compression = match std::env::var("BENCH_COMPRESSION").as_deref() {
            Ok("1") => CompressionMode::Enabled { level },
            _ => CompressionMode::Disabled,
        };
        Self { edge, compression }
    }
}

/// Shared metrics bridge populated with [`RunningApp::metrics()`] immediately after `listen()`.
#[injectable]
#[derive(Debug)]
pub struct BenchMetricsState {
    metrics: OnceLock<Arc<Metrics>>,
    before_hits: AtomicU64,
    edge_enabled: AtomicBool,
}

impl BenchMetricsState {
    /// Attaches live `nestjx-http` metrics from [`RunningApp::metrics()`].
    pub fn attach(&self, metrics: Arc<Metrics>) {
        let _ = self.metrics.set(metrics);
    }

    /// Configures whether `cacheHits` is reported in `/benchmark-metrics`.
    pub fn configure_edge(&self, mode: EdgeMode) {
        self.edge_enabled
            .store(matches!(mode, EdgeMode::Enabled), Ordering::Relaxed);
    }

    fn current_cache_hits(&self) -> u64 {
        self.metrics
            .get()
            .and_then(|m| m.edge_short_circuits.get("cache"))
            .map_or(0, |counter| counter.load(Ordering::Relaxed))
    }

    /// Records the current cache hit counter as the baseline for the next measured window.
    pub fn reset(&self) {
        let hits = self.current_cache_hits();
        self.before_hits.store(hits, Ordering::Relaxed);
    }

    /// Returns the `/benchmark-metrics` payload matching `server.mts`.
    #[must_use]
    pub fn snapshot(&self) -> BenchmarkMetricsResponse {
        let cache_hits = if self.edge_enabled.load(Ordering::Relaxed) {
            let current = self.current_cache_hits();
            let before = self.before_hits.load(Ordering::Relaxed);
            Some(current.saturating_sub(before))
        } else {
            None
        };
        BenchmarkMetricsResponse {
            runtime: "native-rust",
            event_loop_p50_ms: None,
            event_loop_p99_ms: None,
            cache_hits,
        }
    }

    /// Returns the extended `/__metrics` snapshot including `nestjx-http` counters.
    #[must_use]
    pub fn extended_snapshot(&self) -> ExtendedMetricsResponse {
        let base = self.snapshot();
        let (requests, active, rejected_overload, edge_short_circuits) =
            if let Some(metrics) = self.metrics.get() {
                let short_circuits = metrics
                    .edge_short_circuits
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), v.load(Ordering::Relaxed)))
                    .collect();
                (
                    metrics.requests.load(Ordering::Relaxed),
                    metrics.active.load(Ordering::Relaxed),
                    metrics.rejected_overload.load(Ordering::Relaxed),
                    short_circuits,
                )
            } else {
                (0, 0, 0, BTreeMap::new())
            };
        ExtendedMetricsResponse {
            runtime: base.runtime,
            event_loop_p50_ms: base.event_loop_p50_ms,
            event_loop_p99_ms: base.event_loop_p99_ms,
            cache_hits: base.cache_hits,
            requests,
            active,
            rejected_overload,
            edge_short_circuits,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct JsonMessage {
    pub message: &'static str,
}

#[derive(Debug, Serialize)]
pub struct SmallResponse {
    pub ok: bool,
    pub id: u32,
}

#[derive(Debug, Serialize)]
pub struct MediumItem {
    pub id: usize,
    pub label: String,
    pub active: bool,
}

#[derive(Debug, Serialize)]
pub struct MediumResponse {
    pub items: Vec<MediumItem>,
}

/// Request DTO mirroring `ValidationPipe({ transform: true, whitelist: true })`
/// (unknown fields are silently ignored/stripped; `name` len >= 1 and `quantity` >= 0).
#[derive(Debug, Deserialize)]
pub struct ValidateInput {
    pub name: String,
    pub quantity: i64,
}

impl Validate for ValidateInput {
    fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        if self.name.is_empty() {
            errors.push("name must be longer than or equal to 1 characters".to_owned());
        }
        if self.quantity < 0 {
            errors.push("quantity must not be less than 0".to_owned());
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ValidateResponse {
    pub name: String,
    pub quantity: i64,
}

#[derive(Debug, Serialize)]
pub struct CompressionItem {
    pub id: usize,
    pub category: String,
    pub description: String,
}

#[derive(Debug, Serialize)]
pub struct CompressionResponse {
    pub items: Vec<CompressionItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: usize,
    pub sku: String,
    pub name: String,
    pub category: String,
    pub price_cents: usize,
    pub currency: &'static str,
    pub stock: usize,
    pub tags: [&'static str; 3],
    pub image: String,
}

#[derive(Debug, Serialize)]
pub struct CatalogResponse {
    pub page: u32,
    pub items: Vec<CatalogItem>,
}

#[derive(Debug, Serialize)]
pub struct ResetResponse {
    pub reset: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BenchmarkMetricsResponse {
    pub runtime: &'static str,
    pub event_loop_p50_ms: Option<f64>,
    pub event_loop_p99_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_hits: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtendedMetricsResponse {
    pub runtime: &'static str,
    pub event_loop_p50_ms: Option<f64>,
    pub event_loop_p99_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cache_hits: Option<u64>,
    pub requests: u64,
    pub active: u64,
    pub rejected_overload: u64,
    pub edge_short_circuits: BTreeMap<String, u64>,
}

/// Generates the exact 25,122-byte catalog JSON matching `server.mts:catalog()`.
#[must_use]
pub fn build_catalog() -> CatalogResponse {
    let items = (0..128)
        .map(|id| CatalogItem {
            id,
            sku: format!("SKU-{}", 73_045 + id * 17),
            name: format!("Trail shoe {id}"),
            category: format!("footwear-{}", id % 8),
            price_cents: 4_999 + 23 * id,
            currency: "USD",
            stock: id % 37,
            tags: [
                "running",
                "outdoor",
                if id % 2 == 1 { "waterproof" } else { "mesh" },
            ],
            image: format!("/products/{id}/primary.webp"),
        })
        .collect();
    CatalogResponse { page: 1, items }
}

/// Core benchmark routes active in all modes.
#[injectable]
#[derive(Debug)]
pub struct Workloads {
    metrics: Arc<BenchMetricsState>,
}

#[controller]
impl Workloads {
    #[get("/json")]
    #[edge(auth = false)]
    pub fn json(&self) -> Json<JsonMessage> {
        Json(JsonMessage { message: "hello" })
    }

    #[get("/small")]
    #[edge(auth = false)]
    pub fn small(&self) -> Json<SmallResponse> {
        Json(SmallResponse { ok: true, id: 1 })
    }

    #[get("/medium")]
    #[edge(auth = false)]
    pub fn medium(&self) -> Json<MediumResponse> {
        let items = (0..32)
            .map(|id| MediumItem {
                id,
                label: format!("item-{id}"),
                active: id % 2 == 0,
            })
            .collect();
        Json(MediumResponse { items })
    }

    #[post("/validate")]
    #[http_code(201)]
    #[edge(auth = false)]
    pub fn validate(&self, Json(body): Json<ValidateInput>) -> Json<ValidateResponse> {
        Json(ValidateResponse {
            name: body.name,
            quantity: body.quantity,
        })
    }

    #[get("/compression")]
    #[edge(auth = false)]
    pub fn compression(&self) -> Json<CompressionResponse> {
        let description = "benchmark payload ".repeat(8);
        let items = (0..128)
            .map(|id| CompressionItem {
                id,
                category: format!("category-{}", id % 8),
                description: description.clone(),
            })
            .collect();
        Json(CompressionResponse { items })
    }

    #[post("/benchmark-metrics/reset")]
    #[http_code(201)]
    #[edge(auth = false, rate_limit = false)]
    pub fn reset_metrics(&self) -> Json<ResetResponse> {
        self.metrics.reset();
        Json(ResetResponse { reset: true })
    }

    #[get("/benchmark-metrics")]
    #[edge(auth = false, rate_limit = false)]
    pub fn benchmark_metrics(&self) -> Json<BenchmarkMetricsResponse> {
        Json(self.metrics.snapshot())
    }

    #[get("/__metrics")]
    #[edge(auth = false, rate_limit = false)]
    pub fn internal_metrics(&self) -> Json<ExtendedMetricsResponse> {
        Json(self.metrics.extended_snapshot())
    }
}

/// Edge-offload benchmark routes mounted ONLY when `BENCH_EDGE=1`.
#[injectable]
#[derive(Debug)]
pub struct EdgeWorkloads;

#[controller]
impl EdgeWorkloads {
    #[get("/catalog")]
    #[edge(auth = true)]
    pub fn private_catalog(&self) -> Json<CatalogResponse> {
        Json(build_catalog())
    }

    #[get("/public")]
    #[edge(auth = false, cache_ttl_ms = 300000)]
    pub fn public_catalog(&self) -> Json<CatalogResponse> {
        Json(build_catalog())
    }
}

#[module(providers = [BenchMetricsState], controllers = [Workloads])]
#[derive(Debug)]
pub struct BaseBenchmarkModule;

#[module(providers = [BenchMetricsState], controllers = [Workloads, EdgeWorkloads])]
#[derive(Debug)]
pub struct EdgeBenchmarkModule;

/// Builds the benchmark `NestJxApp` with identical resource limits and optional edge/compression
/// layers to `benchmarks/cost-efficiency/server.mts`.
pub fn build_app(config: BenchConfig) -> Result<NestJxApp, AppError> {
    let mut app = match config.edge {
        EdgeMode::Disabled => NestJxApp::create::<BaseBenchmarkModule>()?,
        EdgeMode::Enabled => NestJxApp::create::<EdgeBenchmarkModule>()?,
    };

    let state = app.container().resolve::<BenchMetricsState>()?;
    state.configure_edge(config.edge);

    app = app.disable_openapi().limits(Limits {
        max_connections: 1024,
        max_concurrent_requests: 128,
        max_body_bytes: 1_048_576,
        ..Limits::default()
    });

    if matches!(config.edge, EdgeMode::Enabled) {
        app = app
            .edge_rate_limit(RateLimitConfig {
                capacity: RATE_LIMIT_CAPACITY,
                refill_per_second: RATE_LIMIT_CAPACITY,
            })
            .edge_jwt(JwtConfig::hs256(
                JWT_SECRET.as_bytes(),
                JWT_ISSUER,
                JWT_AUDIENCE,
            ))
            .edge_cache(CacheConfig {
                max_bytes: CACHE_MAX_BYTES,
            });
    }

    if let CompressionMode::Enabled { level } = config.compression {
        app = app.compression(CompressionConfig {
            encodings: vec![CompressionEncoding::Gzip, CompressionEncoding::Brotli],
            threshold: 1,
            level,
        });
    }

    Ok(app)
}

/// Attaches the live [`RunningApp::metrics()`] handle into the DI-managed [`BenchMetricsState`].
pub fn attach_runtime_metrics(running: &RunningApp) -> Result<(), AppError> {
    let state = running.container().resolve::<BenchMetricsState>()?;
    state.attach(running.metrics());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_payload_matches_exact_25122_bytes() {
        let bytes = serde_json::to_vec(&build_catalog()).unwrap();
        assert_eq!(bytes.len(), 25_122);
    }
}
