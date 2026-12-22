use std::{
    collections::HashMap,
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    time::{SystemTime, UNIX_EPOCH},
};

use flate2::read::GzDecoder;
use jsonwebtoken::{Algorithm, EncodingKey, Header, encode};
use nestjx_bench_native::{
    BenchConfig, CompressionMode, EdgeMode, JWT_AUDIENCE, JWT_ISSUER, JWT_SECRET,
    attach_runtime_metrics, build_app,
};
use serde::Serialize;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct HttpResp {
    status: u16,
    headers: HashMap<String, String>,
    body: Vec<u8>,
}

impl HttpResp {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    fn json(&self) -> TestResult<serde_json::Value> {
        Ok(serde_json::from_slice(&self.body)?)
    }
}

async fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> TestResult<HttpResp> {
    let mut stream = TcpStream::connect(addr).await?;
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await?;

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await?;

    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("missing HTTP header terminator")?;
    let head = std::str::from_utf8(&raw[..split])?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .ok_or("missing status line")?
        .split_whitespace()
        .nth(1)
        .ok_or("missing status code")?
        .parse()?;
    let mut parsed_headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            parsed_headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
        }
    }
    Ok(HttpResp {
        status,
        headers: parsed_headers,
        body: raw[split + 4..].to_vec(),
    })
}

fn ephemeral_addr() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

#[derive(Serialize)]
struct Claims<'a> {
    sub: &'a str,
    iss: &'a str,
    aud: &'a str,
    exp: u64,
}

fn sign_test_jwt() -> TestResult<String> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let claims = Claims {
        sub: "benchmark",
        iss: JWT_ISSUER,
        aud: JWT_AUDIENCE,
        exp: now + 3600,
    };
    let token = encode(
        &Header::new(Algorithm::HS256),
        &claims,
        &EncodingKey::from_secret(JWT_SECRET.as_bytes())?,
    )?;
    Ok(token)
}

#[tokio::test]
async fn base_routes_and_compression_match_server_mts_contract() -> TestResult {
    let app = build_app(BenchConfig {
        edge: EdgeMode::Disabled,
        compression: CompressionMode::Enabled { level: 5 },
    })?;
    let running = app.listen(ephemeral_addr()).await?;
    attach_runtime_metrics(&running)?;
    let addr = running.address();

    let json_res = send_http(addr, "GET", "/json", &[], &[]).await?;
    assert_eq!(json_res.status, 200);
    assert_eq!(json_res.json()?, serde_json::json!({ "message": "hello" }));

    let small_res = send_http(addr, "GET", "/small", &[], &[]).await?;
    assert_eq!(small_res.status, 200);
    assert_eq!(
        small_res.json()?,
        serde_json::json!({ "ok": true, "id": 1 })
    );

    let med_res = send_http(addr, "GET", "/medium", &[], &[]).await?;
    assert_eq!(med_res.status, 200);
    assert_eq!(med_res.json()?["items"].as_array().map(Vec::len), Some(32));

    // POST /validate returns 201 and strips unknown fields (whitelist: true parity).
    let val_res = send_http(
        addr,
        "POST",
        "/validate",
        &[("Content-Type", "application/json")],
        br#"{"name":"widget","quantity":3,"extra":"ignored"}"#,
    )
    .await?;
    assert_eq!(val_res.status, 201);
    assert_eq!(
        val_res.json()?,
        serde_json::json!({ "name": "widget", "quantity": 3 })
    );

    // Invalid payloads return 400.
    let bad_val = send_http(
        addr,
        "POST",
        "/validate",
        &[("Content-Type", "application/json")],
        br#"{"name":"","quantity":-1}"#,
    )
    .await?;
    assert_eq!(bad_val.status, 400);

    // GET /compression supports identity and gzip.
    let id_res = send_http(
        addr,
        "GET",
        "/compression",
        &[("Accept-Encoding", "identity")],
        &[],
    )
    .await?;
    assert_eq!(id_res.status, 200);
    assert_eq!(id_res.header("content-encoding"), None);
    let id_json = id_res.json()?;
    assert_eq!(id_json["items"].as_array().map(Vec::len), Some(128));

    let gz_res = send_http(
        addr,
        "GET",
        "/compression",
        &[("Accept-Encoding", "gzip")],
        &[],
    )
    .await?;
    assert_eq!(gz_res.status, 200);
    assert_eq!(gz_res.header("content-encoding"), Some("gzip"));
    let mut decoder = GzDecoder::new(&gz_res.body[..]);
    let mut decoded = Vec::new();
    decoder.read_to_end(&mut decoded)?;
    let gz_json: serde_json::Value = serde_json::from_slice(&decoded)?;
    assert_eq!(gz_json, id_json);

    // Metrics routes return 201 on reset and native-rust runtime marker without cacheHits when edge=off.
    let reset_res = send_http(addr, "POST", "/benchmark-metrics/reset", &[], &[]).await?;
    assert_eq!(reset_res.status, 201);
    assert_eq!(reset_res.json()?, serde_json::json!({ "reset": true }));

    let metrics_res = send_http(addr, "GET", "/benchmark-metrics", &[], &[]).await?;
    assert_eq!(metrics_res.status, 200);
    let metrics_json = metrics_res.json()?;
    assert_eq!(metrics_json["runtime"], "native-rust");
    assert!(metrics_json["eventLoopP50Ms"].is_null());
    assert!(metrics_json["eventLoopP99Ms"].is_null());
    assert!(metrics_json.get("cacheHits").is_none());

    // OpenAPI is disabled on the benchmark server.
    let docs_res = send_http(addr, "GET", "/docs", &[], &[]).await?;
    assert_eq!(docs_res.status, 404);

    running.stop().await?;
    Ok(())
}

#[tokio::test]
async fn edge_offload_routes_enforce_jwt_rate_limit_cache_and_metrics() -> TestResult {
    let app = build_app(BenchConfig {
        edge: EdgeMode::Enabled,
        compression: CompressionMode::Enabled { level: 5 },
    })?;
    let running = app.listen(ephemeral_addr()).await?;
    attach_runtime_metrics(&running)?;
    let addr = running.address();

    // Invalid JWT gets 401.
    let unauth = send_http(
        addr,
        "GET",
        "/catalog",
        &[("Authorization", "Bearer invalid")],
        &[],
    )
    .await?;
    assert_eq!(unauth.status, 401);

    // Valid JWT gets 200 with exact 25,122-byte identity JSON + rate-limit header.
    let token = sign_test_jwt()?;
    let auth_header = format!("Bearer {token}");
    let private_res = send_http(
        addr,
        "GET",
        "/catalog",
        &[
            ("Authorization", &auth_header),
            ("Accept-Encoding", "identity"),
        ],
        &[],
    )
    .await?;
    assert_eq!(private_res.status, 200);
    assert_eq!(private_res.body.len(), 25_122);
    assert!(private_res.header("x-ratelimit-remaining").is_some());

    // /public caches response -> second call is x-nestjx-cache: HIT.
    let pub1 = send_http(
        addr,
        "GET",
        "/public",
        &[("Accept-Encoding", "identity")],
        &[],
    )
    .await?;
    assert_eq!(pub1.status, 200);
    assert_eq!(pub1.body, private_res.body);

    // Reset metrics baseline, then issue 2 cached public requests.
    let reset = send_http(addr, "POST", "/benchmark-metrics/reset", &[], &[]).await?;
    assert_eq!(reset.status, 201);

    for _ in 0..2 {
        let hit = send_http(
            addr,
            "GET",
            "/public",
            &[("Accept-Encoding", "identity")],
            &[],
        )
        .await?;
        assert_eq!(hit.status, 200);
        assert_eq!(hit.header("x-nestjx-cache"), Some("HIT"));
        assert!(hit.header("x-ratelimit-remaining").is_some());
    }

    let metrics = send_http(addr, "GET", "/benchmark-metrics", &[], &[])
        .await?
        .json()?;
    assert_eq!(metrics["runtime"], "native-rust");
    assert_eq!(metrics["cacheHits"], 2);

    let extended = send_http(addr, "GET", "/__metrics", &[], &[])
        .await?
        .json()?;
    assert_eq!(extended["runtime"], "native-rust");
    assert_eq!(extended["cacheHits"], 2);
    assert!(extended["requests"].as_u64().unwrap_or(0) >= 5);
    assert!(extended["edgeShortCircuits"]["cache"].as_u64().unwrap_or(0) >= 2);

    running.stop().await?;
    Ok(())
}
