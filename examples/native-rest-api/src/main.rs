use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use native_rest_api::{AppEdgeConfig, build_app_with_edge};
use nestjx_native::prelude::*;

fn edge_config_from_env() -> AppEdgeConfig {
    let jwt = std::env::var("JWT_SECRET").ok().map(|secret| {
        let issuer = std::env::var("JWT_ISSUER").unwrap_or_else(|_| "nestjx".to_owned());
        let audience = std::env::var("JWT_AUDIENCE").unwrap_or_else(|_| "nestjx-api".to_owned());
        JwtConfig::hs256(secret.into_bytes(), issuer, audience)
    });

    let rate_limit = std::env::var("RATE_LIMIT_CAPACITY")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .map(|capacity| {
            let refill_per_second = std::env::var("RATE_LIMIT_REFILL")
                .ok()
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(capacity);
            RateLimitConfig {
                capacity,
                refill_per_second,
            }
        });

    let cache = std::env::var("CACHE_MAX_BYTES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .map(|max_bytes| CacheConfig { max_bytes });

    let compression = std::env::var("COMPRESSION_ENABLED")
        .ok()
        .filter(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .map(|_| CompressionConfig {
            encodings: vec![
                CompressionEncoding::Gzip,
                CompressionEncoding::Brotli,
                CompressionEncoding::Zstd,
            ],
            threshold: 1024,
            level: 4,
        });

    AppEdgeConfig {
        jwt,
        rate_limit,
        cache,
        compression,
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|raw| raw.parse::<u16>().ok())
        .unwrap_or(3001);
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);

    let app = build_app_with_edge(edge_config_from_env())?;
    let running = app.listen(addr).await?;
    println!(
        "NestJX native REST API listening on http://{}",
        running.address()
    );
    println!(
        "OpenAPI docs available at http://{}/docs",
        running.address()
    );

    tokio::signal::ctrl_c().await?;
    running.stop().await?;
    Ok(())
}
