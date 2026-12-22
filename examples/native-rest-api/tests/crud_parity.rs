use std::{
    collections::HashMap,
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr},
};

use flate2::read::GzDecoder;
use jsonwebtoken::{EncodingKey, Header, encode};
use native_rest_api::{AppEdgeConfig, Item, build_app, build_app_with_edge};
use nestjx_native::prelude::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
};

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

struct HttpResponseData {
    status: u16,
    headers: HashMap<String, Vec<String>>,
    body: Vec<u8>,
}

impl HttpResponseData {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .and_then(|vals| vals.first())
            .map(String::as_str)
    }

    fn json(&self) -> TestResult<serde_json::Value> {
        Ok(serde_json::from_slice(&self.body)?)
    }

    fn text(&self) -> TestResult<String> {
        Ok(String::from_utf8(self.body.clone())?)
    }
}

async fn send_http(
    addr: SocketAddr,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> TestResult<HttpResponseData> {
    let mut stream = TcpStream::connect(addr).await?;
    let mut raw_req =
        format!("{method} {target} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n");
    for (k, v) in headers {
        raw_req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        raw_req.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    raw_req.push_str("\r\n");
    stream.write_all(raw_req.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await?;

    let mut raw_res = Vec::new();
    stream.read_to_end(&mut raw_res).await?;

    let header_end = raw_res
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("missing HTTP header terminator")?;
    let head = std::str::from_utf8(&raw_res[..header_end])?;
    let mut lines = head.split("\r\n");
    let status: u16 = lines
        .next()
        .ok_or("missing status line")?
        .split_whitespace()
        .nth(1)
        .ok_or("missing status code")?
        .parse()?;

    let mut parsed_headers: HashMap<String, Vec<String>> = HashMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            parsed_headers
                .entry(name.trim().to_ascii_lowercase())
                .or_default()
                .push(value.trim().to_owned());
        }
    }

    Ok(HttpResponseData {
        status,
        headers: parsed_headers,
        body: raw_res[header_end + 4..].to_vec(),
    })
}

fn localhost_ephemeral() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

#[tokio::test]
async fn crud_parity_with_examples_rest_api_and_openapi_docs() -> TestResult {
    let running = build_app()?.listen(localhost_ephemeral()).await?;
    let addr = running.address();

    // POST /api/items -> 201 + X-Resource-Type: item + Item JSON.
    let created = send_http(
        addr,
        "POST",
        "/api/items",
        &[("Content-Type", "application/json")],
        br#"{"name":"NestJX"}"#,
    )
    .await?;
    assert_eq!(created.status, 201);
    assert_eq!(created.header("x-resource-type"), Some("item"));
    let item: Item = serde_json::from_slice(&created.body)?;
    assert_eq!(
        item,
        Item {
            id: 1,
            name: "NestJX".to_owned()
        }
    );

    // GET /api/items/{id}
    let fetched = send_http(addr, "GET", "/api/items/1", &[], b"").await?;
    assert_eq!(fetched.status, 200);
    assert_eq!(serde_json::from_slice::<Item>(&fetched.body)?, item);

    // GET /api/items (no search, empty ?search=, matching search, non-matching search)
    let all = send_http(addr, "GET", "/api/items", &[], b"").await?;
    assert_eq!(all.status, 200);
    assert_eq!(
        serde_json::from_slice::<Vec<Item>>(&all.body)?,
        vec![item.clone()]
    );

    let empty_search = send_http(addr, "GET", "/api/items?search=", &[], b"").await?;
    assert_eq!(empty_search.status, 200);
    assert_eq!(
        serde_json::from_slice::<Vec<Item>>(&empty_search.body)?,
        vec![item.clone()]
    );

    let matched = send_http(addr, "GET", "/api/items?search=nest", &[], b"").await?;
    assert_eq!(matched.status, 200);
    assert_eq!(
        serde_json::from_slice::<Vec<Item>>(&matched.body)?,
        vec![item.clone()]
    );

    let missing_search = send_http(addr, "GET", "/api/items?search=missing", &[], b"").await?;
    assert_eq!(missing_search.status, 200);
    assert!(serde_json::from_slice::<Vec<Item>>(&missing_search.body)?.is_empty());

    // Duplicate ?search=a&search=b -> 400 "Provide only one search term"
    let dup_search = send_http(addr, "GET", "/api/items?search=a&search=b", &[], b"").await?;
    assert_eq!(dup_search.status, 400);
    assert_eq!(
        dup_search.json()?["message"],
        "Provide only one search term"
    );

    // Validation & deny_unknown_fields -> 400
    let invalid_extra = send_http(
        addr,
        "POST",
        "/api/items",
        &[("Content-Type", "application/json")],
        br#"{"name":"","extra":true}"#,
    )
    .await?;
    assert_eq!(invalid_extra.status, 400);

    let unknown_only = send_http(
        addr,
        "POST",
        "/api/items",
        &[("Content-Type", "application/json")],
        br#"{"name":"Valid","extra":true}"#,
    )
    .await?;
    assert_eq!(unknown_only.status, 400);

    let too_long_payload = serde_json::json!({ "name": "a".repeat(81) }).to_string();
    let too_long = send_http(
        addr,
        "POST",
        "/api/items",
        &[("Content-Type", "application/json")],
        too_long_payload.as_bytes(),
    )
    .await?;
    assert_eq!(too_long.status, 400);
    assert!(too_long.json()?["message"].is_array());

    // Non-numeric Path<u64> -> 400
    assert_eq!(
        send_http(addr, "GET", "/api/items/not-an-id", &[], b"")
            .await?
            .status,
        400
    );

    // PUT validation (400) and update (200)
    let bad_put = send_http(
        addr,
        "PUT",
        "/api/items/1",
        &[("Content-Type", "application/json")],
        br#"{"name":""}"#,
    )
    .await?;
    assert_eq!(bad_put.status, 400);

    let ok_put = send_http(
        addr,
        "PUT",
        "/api/items/1",
        &[("Content-Type", "application/json")],
        br#"{"name":"updated"}"#,
    )
    .await?;
    assert_eq!(ok_put.status, 200);
    assert_eq!(
        serde_json::from_slice::<Item>(&ok_put.body)?,
        Item {
            id: 1,
            name: "updated".to_owned()
        }
    );

    let after_put = send_http(addr, "GET", "/api/items/1", &[], b"").await?;
    assert_eq!(after_put.status, 200);
    assert_eq!(after_put.json()?["name"], "updated");

    // DELETE -> 204 empty body, subsequent GET/DELETE -> 404 "Item not found"
    let deleted = send_http(addr, "DELETE", "/api/items/1", &[], b"").await?;
    assert_eq!(deleted.status, 204);
    assert!(deleted.body.is_empty());

    let missing = send_http(addr, "GET", "/api/items/1", &[], b"").await?;
    assert_eq!(missing.status, 404);
    let missing_json = missing.json()?;
    assert_eq!(missing_json["statusCode"], 404);
    assert_eq!(missing_json["message"], "Item not found");

    assert_eq!(
        send_http(addr, "DELETE", "/api/items/1", &[], b"")
            .await?
            .status,
        404
    );

    // /docs (Swagger UI HTML) & /docs/openapi.json (OpenAPI 3.1.0)
    let docs = send_http(addr, "GET", "/docs", &[], b"").await?;
    assert_eq!(docs.status, 200);
    let docs_html = docs.text()?;
    assert!(docs_html.contains("SwaggerUIBundle"));
    assert!(docs_html.contains("/docs/openapi.json"));

    let openapi_res = send_http(addr, "GET", "/docs/openapi.json", &[], b"").await?;
    assert_eq!(openapi_res.status, 200);
    let openapi = openapi_res.json()?;
    assert_eq!(openapi["openapi"], "3.1.0");
    assert!(openapi["paths"]["/api/items"]["get"].is_object());
    assert!(openapi["paths"]["/api/items"]["post"].is_object());
    assert!(openapi["paths"]["/api/items/{id}"]["get"].is_object());
    assert!(openapi["paths"]["/api/items/{id}"]["put"].is_object());
    assert!(openapi["paths"]["/api/items/{id}"]["delete"].is_object());
    assert!(openapi["components"]["schemas"]["Item"].is_object());
    assert!(openapi["components"]["schemas"]["ItemDto"].is_object());

    running.stop().await?;
    Ok(())
}

#[tokio::test]
async fn native_rest_api_with_full_nestjx_edge_pipeline() -> TestResult {
    let secret = [42u8; 32];
    let running = build_app_with_edge(AppEdgeConfig {
        jwt: Some(JwtConfig::hs256(secret, "nestjx", "nestjx-api")),
        rate_limit: Some(RateLimitConfig {
            capacity: 5,
            refill_per_second: 1,
        }),
        cache: Some(CacheConfig {
            max_bytes: 1024 * 64,
        }),
        compression: Some(CompressionConfig {
            encodings: vec![CompressionEncoding::Gzip],
            threshold: 32,
            level: 4,
        }),
    })?
    .listen(localhost_ephemeral())
    .await?;
    let addr = running.address();

    // Docs stay public and exempt from JWT/rate-limit.
    assert_eq!(send_http(addr, "GET", "/docs", &[], b"").await?.status, 200);
    assert_eq!(
        send_http(addr, "GET", "/docs/openapi.json", &[], b"")
            .await?
            .status,
        200
    );

    // /api/items requires JWT when edge_jwt is enabled.
    assert_eq!(
        send_http(addr, "GET", "/api/items", &[], b"").await?.status,
        401
    );

    // Valid JWT grants access to /api/items and /api/me (with decoded AuthClaims).
    let future = jsonwebtoken::get_current_timestamp() + 120;
    let key = EncodingKey::from_secret(&secret)?;
    let token = encode(
        &Header::default(),
        &serde_json::json!({
            "iss": "nestjx",
            "aud": "nestjx-api",
            "exp": future,
            "sub": "rustacean"
        }),
        &key,
    )?;
    let auth_header = format!("Bearer {token}");

    let me = send_http(
        addr,
        "GET",
        "/api/me",
        &[("Authorization", &auth_header)],
        b"",
    )
    .await?;
    assert_eq!(me.status, 200);
    assert_eq!(me.json()?["sub"], "rustacean");

    // Public /api/catalog supports caching (MISS -> HIT) and gzip compression.
    let miss = send_http(
        addr,
        "GET",
        "/api/catalog",
        &[("Accept-Encoding", "gzip")],
        b"",
    )
    .await?;
    assert_eq!(miss.status, 200);
    assert_eq!(miss.header("x-nestjx-cache"), Some("MISS"));
    assert_eq!(miss.header("content-encoding"), Some("gzip"));
    let mut decoder = GzDecoder::new(miss.body.as_slice());
    let mut text = String::new();
    decoder.read_to_string(&mut text)?;
    let catalog: serde_json::Value = serde_json::from_str(&text)?;
    assert_eq!(catalog["mode"], "native-rust");

    let hit = send_http(
        addr,
        "GET",
        "/api/catalog",
        &[("Accept-Encoding", "gzip")],
        b"",
    )
    .await?;
    assert_eq!(hit.status, 200);
    assert_eq!(hit.header("x-nestjx-cache"), Some("HIT"));

    // Exhaust remaining rate limit (5 total capacity: 4 requests consumed above).
    let fifth = send_http(
        addr,
        "GET",
        "/api/items",
        &[("Authorization", &auth_header)],
        b"",
    )
    .await?;
    assert_eq!(fifth.status, 200);
    let sixth = send_http(
        addr,
        "GET",
        "/api/items",
        &[("Authorization", &auth_header)],
        b"",
    )
    .await?;
    assert_eq!(sixth.status, 429);

    running.stop().await?;
    Ok(())
}
