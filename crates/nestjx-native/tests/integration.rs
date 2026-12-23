use std::{
    collections::HashMap,
    io::Read,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    sync::atomic::{AtomicUsize, Ordering},
};

use flate2::read::GzDecoder;
use jsonwebtoken::{EncodingKey, Header, encode};
use nestjx_native::prelude::*;
use serde::{Deserialize, Serialize};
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
    let status_line = lines.next().ok_or("missing status line")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .ok_or("missing HTTP status code")?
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

    let raw_body = &raw_res[header_end + 4..];
    let is_chunked = parsed_headers.get("transfer-encoding").is_some_and(|vals| {
        vals.iter()
            .any(|v| v.to_ascii_lowercase().contains("chunked"))
    });
    let body = if is_chunked {
        decode_chunked(raw_body)?
    } else {
        raw_body.to_vec()
    };

    Ok(HttpResponseData {
        status,
        headers: parsed_headers,
        body,
    })
}

fn decode_chunked(mut input: &[u8]) -> TestResult<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(pos) = input.windows(2).position(|w| w == b"\r\n") {
        let size_str = std::str::from_utf8(&input[..pos])?.trim();
        let size = usize::from_str_radix(size_str, 16)?;
        input = &input[pos + 2..];
        if size == 0 {
            break;
        }
        out.extend_from_slice(&input[..size]);
        input = &input[size + 2..];
    }
    Ok(out)
}

fn localhost_ephemeral() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn sign_hs256(secret: &[u8], claims: &serde_json::Value) -> TestResult<String> {
    let key = EncodingKey::from_secret(secret)?;
    Ok(encode(&Header::default(), claims, &key)?)
}

#[injectable]
#[derive(Debug)]
struct CounterService {
    hits: AtomicUsize,
}

impl CounterService {
    fn bump(&self) -> usize {
        self.hits.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn count(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Deserialize, Serialize, OpenApiSchema)]
#[serde(deny_unknown_fields)]
struct CreateNoteDto {
    title: String,
}

impl Validate for CreateNoteDto {
    fn validate(&self) -> Result<(), Vec<String>> {
        if self.title.trim().is_empty() {
            return Err(vec!["title must not be empty".to_owned()]);
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize, OpenApiSchema)]
struct NoteResponse {
    id: u64,
    title: String,
}

#[derive(Debug, Deserialize)]
struct SearchQuery {
    search: Option<String>,
    page: Option<u32>,
    #[serde(default)]
    tag: Vec<String>,
}

#[derive(Debug, Deserialize)]
struct OrgRepoPath {
    org: String,
    id: u64,
}

#[derive(Debug, Deserialize, Serialize)]
struct UserClaims {
    sub: String,
    role: String,
}

#[injectable]
#[derive(Debug)]
struct DemoController {
    counter: Arc<CounterService>,
    #[inject(default)]
    marker: String,
}

#[controller("/demo")]
impl DemoController {
    /// Echo query parameters with strict scalar duplicate rejection.
    #[get("/search")]
    pub fn search(&self, Query(q): Query<SearchQuery>) -> Json<serde_json::Value> {
        Json(serde_json::json!({
            "search": q.search,
            "page": q.page,
            "tag": q.tag,
            "marker": self.marker
        }))
    }

    /// Percent-decode a string path parameter.
    #[get("/name/{name}")]
    pub fn by_name(&self, Path(name): Path<String>) -> Json<serde_json::Value> {
        Json(serde_json::json!({ "name": name }))
    }

    /// Multi-parameter struct path extraction.
    #[get("/orgs/{org}/repos/{id}")]
    pub fn org_repo(&self, Path(params): Path<OrgRepoPath>) -> Json<serde_json::Value> {
        Json(serde_json::json!({ "org": params.org, "id": params.id }))
    }

    /// Async POST with validation, 201 status, and custom header.
    #[post("/notes")]
    #[http_code(201)]
    #[header("X-Note-Created", "true")]
    #[openapi(request = CreateNoteDto, response = NoteResponse)]
    pub async fn create_note(
        &self,
        Json(dto): Json<CreateNoteDto>,
    ) -> Result<Json<NoteResponse>, HttpError> {
        let id = self.counter.bump() as u64;
        Ok(Json(NoteResponse {
            id,
            title: dto.title,
        }))
    }

    /// DELETE returning 204 on success or 404 when id == 0.
    #[delete("/notes/:id")]
    #[http_code(204)]
    pub fn delete_note(&self, Path(id): Path<u64>) -> Result<(), HttpError> {
        if id == 0 {
            return Err(HttpError::not_found("Note not found"));
        }
        Ok(())
    }

    /// Returns internal error without exposing details.
    #[get("/fail")]
    pub fn fail(&self) -> Result<String, HttpError> {
        Err(HttpError::internal())
    }

    /// Returns a large JSON payload for compression testing.
    #[get("/large")]
    #[edge(auth = false)]
    pub fn large(&self) -> Json<serde_json::Value> {
        Json(serde_json::json!({
            "payload": "nestjx-native-rust-compression-".repeat(64)
        }))
    }
}

#[module(providers = [CounterService], controllers = [DemoController])]
struct DemoModule;

#[tokio::test]
async fn routing_extractors_validation_errors_and_compression() -> TestResult {
    let app = NestJxApp::create::<DemoModule>()?
        .global_prefix("/api")
        .compression(CompressionConfig {
            encodings: vec![CompressionEncoding::Gzip],
            threshold: 64,
            level: 4,
        })
        .openapi(OpenApiConfig::new("Demo API", "1.0.0"));

    let running = app.listen(localhost_ephemeral()).await?;
    let addr = running.address();

    // Path percent-decoding preserves '+' literally and decodes %20 / %2F.
    let res = send_http(
        addr,
        "GET",
        "/api/demo/name/hello%20world%2Ffoo+bar",
        &[],
        b"",
    )
    .await?;
    assert_eq!(res.status, 200);
    assert_eq!(res.json()?["name"], "hello world/foo+bar");

    // Malformed percent-encoding and invalid UTF-8 return 400.
    assert_eq!(
        send_http(addr, "GET", "/api/demo/name/%ZZ", &[], b"")
            .await?
            .status,
        400
    );
    assert_eq!(
        send_http(addr, "GET", "/api/demo/name/%FF", &[], b"")
            .await?
            .status,
        400
    );

    // Multi-param Path<Struct> works.
    let res = send_http(addr, "GET", "/api/demo/orgs/acme%20inc/repos/42", &[], b"").await?;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.json()?,
        serde_json::json!({ "org": "acme inc", "id": 42 })
    );

    // Query extractor: empty string, plus-as-space, Vec<String>, and strict duplicate scalar rejection.
    let res = send_http(
        addr,
        "GET",
        "/api/demo/search?search=hello+rust&page=3&tag=a&tag=b",
        &[],
        b"",
    )
    .await?;
    assert_eq!(res.status, 200);
    assert_eq!(
        res.json()?,
        serde_json::json!({ "search": "hello rust", "page": 3, "tag": ["a", "b"], "marker": "" })
    );

    let empty_q = send_http(addr, "GET", "/api/demo/search?search=", &[], b"").await?;
    assert_eq!(empty_q.status, 200);
    assert_eq!(empty_q.json()?["search"], "");

    let dup_q = send_http(addr, "GET", "/api/demo/search?search=a&search=b", &[], b"").await?;
    assert_eq!(dup_q.status, 400);
    assert_eq!(dup_q.json()?["statusCode"], 400);

    let bad_page = send_http(addr, "GET", "/api/demo/search?page=abc", &[], b"").await?;
    assert_eq!(bad_page.status, 400);

    // Json<T>: content-type check, unknown fields, validation errors, and 201 + header on success.
    let wrong_ct = send_http(
        addr,
        "POST",
        "/api/demo/notes",
        &[("Content-Type", "text/plain")],
        br#"{"title":"hi"}"#,
    )
    .await?;
    assert_eq!(wrong_ct.status, 415);

    let unknown_field = send_http(
        addr,
        "POST",
        "/api/demo/notes",
        &[("Content-Type", "application/json")],
        br#"{"title":"ok","extra":true}"#,
    )
    .await?;
    assert_eq!(unknown_field.status, 400);

    let empty_title = send_http(
        addr,
        "POST",
        "/api/demo/notes",
        &[("Content-Type", "application/json")],
        br#"{"title":"   "}"#,
    )
    .await?;
    assert_eq!(empty_title.status, 400);
    assert_eq!(
        empty_title.json()?,
        serde_json::json!({
            "statusCode": 400,
            "message": ["title must not be empty"],
            "error": "Bad Request"
        })
    );

    let created = send_http(
        addr,
        "POST",
        "/api/demo/notes",
        &[("Content-Type", "application/json")],
        br#"{"title":"First"}"#,
    )
    .await?;
    assert_eq!(created.status, 201);
    assert_eq!(created.header("x-note-created"), Some("true"));
    assert_eq!(
        created.json()?,
        serde_json::json!({ "id": 1, "title": "First" })
    );

    // DELETE 204 vs 404 (error status is NOT overwritten by #[http_code(204)]).
    let not_found = send_http(addr, "DELETE", "/api/demo/notes/0", &[], b"").await?;
    assert_eq!(not_found.status, 404);
    assert_eq!(not_found.json()?["message"], "Note not found");

    let bad_id = send_http(addr, "DELETE", "/api/demo/notes/abc", &[], b"").await?;
    assert_eq!(bad_id.status, 400);
    assert_eq!(
        bad_id.json()?["message"],
        "Validation failed (numeric string is expected)"
    );

    let deleted = send_http(addr, "DELETE", "/api/demo/notes/1", &[], b"").await?;
    assert_eq!(deleted.status, 204);
    assert!(deleted.body.is_empty());

    // 500 internal error never leaks stack traces.
    let err_500 = send_http(addr, "GET", "/api/demo/fail", &[], b"").await?;
    assert_eq!(err_500.status, 500);
    assert_eq!(
        err_500.json()?,
        serde_json::json!({
            "statusCode": 500,
            "message": "Internal server error",
            "error": "Internal Server Error"
        })
    );

    // Gzip compression via nestjx-http.
    let compressed = send_http(
        addr,
        "GET",
        "/api/demo/large",
        &[("Accept-Encoding", "gzip")],
        b"",
    )
    .await?;
    assert_eq!(compressed.status, 200);
    assert_eq!(compressed.header("content-encoding"), Some("gzip"));
    let mut decoder = GzDecoder::new(compressed.body.as_slice());
    let mut decoded = String::new();
    decoder.read_to_string(&mut decoded)?;
    let decoded_json: serde_json::Value = serde_json::from_str(&decoded)?;
    assert_eq!(
        decoded_json["payload"],
        "nestjx-native-rust-compression-".repeat(64)
    );

    running.stop().await?;
    Ok(())
}

#[injectable]
#[derive(Debug)]
struct EdgeController {
    counter: Arc<CounterService>,
}

#[controller("/edge")]
impl EdgeController {
    /// Protected profile endpoint requiring JWT.
    #[get("/me")]
    #[edge(auth = true)]
    pub fn me(&self, AuthClaims(claims): AuthClaims<UserClaims>) -> Json<UserClaims> {
        Json(claims)
    }

    /// Public cached endpoint.
    #[get("/cached")]
    #[edge(auth = false, cache_ttl_ms = 60_000)]
    pub fn cached(&self) -> Json<serde_json::Value> {
        let count = self.counter.bump();
        Json(serde_json::json!({ "calls": count }))
    }

    /// Public endpoint with strict per-route rate limit (2 burst, 1/s refill).
    #[get("/limited")]
    #[edge(auth = false, rate_limit(2, 1))]
    pub fn limited(&self) -> &'static str {
        "ok"
    }

    /// Public endpoint bypassing global rate limit.
    #[get("/unlimited")]
    #[edge(auth = false, rate_limit = false)]
    pub fn unlimited(&self) -> &'static str {
        "free"
    }
}

#[module(providers = [CounterService], controllers = [EdgeController])]
struct EdgeModule;

#[tokio::test]
async fn edge_pipeline_jwt_rate_limit_cache_and_public_openapi_docs() -> TestResult {
    let secret = [9u8; 32];
    let app = NestJxApp::create::<EdgeModule>()?
        .global_prefix("/api")
        .edge_jwt(JwtConfig::hs256(secret, "nestjx-issuer", "nestjx-aud"))
        .edge_cache(CacheConfig {
            max_bytes: 1024 * 64,
        })
        .openapi(OpenApiConfig::new("Edge API", "2.0.0"));

    let running = app.listen(localhost_ephemeral()).await?;
    let addr = running.address();

    // /docs and /docs/openapi.json MUST stay public (auth: Some(false)) even with JWT enabled.
    let docs = send_http(addr, "GET", "/docs", &[], b"").await?;
    assert_eq!(docs.status, 200);
    assert!(
        docs.header("content-type")
            .ok_or("missing content-type")?
            .contains("text/html")
    );
    let docs_html = docs.text()?;
    assert!(docs_html.contains("SwaggerUIBundle"));
    assert!(docs_html.contains("/docs/openapi.json"));

    let spec_res = send_http(addr, "GET", "/docs/openapi.json", &[], b"").await?;
    assert_eq!(spec_res.status, 200);
    let spec = spec_res.json()?;
    assert_eq!(spec["openapi"], "3.1.0");
    assert_eq!(spec["info"]["title"], "Edge API");
    assert_eq!(
        spec["components"]["securitySchemes"]["bearerAuth"]["scheme"],
        "bearer"
    );
    assert!(spec["paths"]["/api/edge/me"]["get"]["security"].is_array());
    assert!(
        spec["paths"]["/api/edge/cached"]["get"]
            .get("security")
            .is_none()
    );

    // Unknown paths return 404 (not 401) because dispatch_unmatched is off.
    let unknown = send_http(addr, "GET", "/api/does-not-exist", &[], b"").await?;
    assert_eq!(unknown.status, 404);

    // Protected route rejects missing token and spoofed x-nestjx-auth-claims header.
    let no_auth = send_http(
        addr,
        "GET",
        "/api/edge/me",
        &[(
            "x-nestjx-auth-claims",
            "eyJzdWIiOiJmYWtlIiwicm9sZSI6ImFkbWluIn0",
        )],
        b"",
    )
    .await?;
    assert_eq!(no_auth.status, 401);
    assert_eq!(no_auth.header("www-authenticate"), Some("Bearer"));

    // Expired JWT rejected.
    let expired = sign_hs256(
        &secret,
        &serde_json::json!({
            "iss": "nestjx-issuer",
            "aud": "nestjx-aud",
            "exp": 1,
            "sub": "u1",
            "role": "admin"
        }),
    )?;
    let exp_res = send_http(
        addr,
        "GET",
        "/api/edge/me",
        &[("Authorization", &format!("Bearer {expired}"))],
        b"",
    )
    .await?;
    assert_eq!(exp_res.status, 401);

    // Valid JWT passes and AuthClaims decodes payload.
    let future = jsonwebtoken::get_current_timestamp() + 120;
    let valid = sign_hs256(
        &secret,
        &serde_json::json!({
            "iss": "nestjx-issuer",
            "aud": "nestjx-aud",
            "exp": future,
            "sub": "user-42",
            "role": "operator"
        }),
    )?;
    let authed = send_http(
        addr,
        "GET",
        "/api/edge/me",
        &[("Authorization", &format!("Bearer {valid}"))],
        b"",
    )
    .await?;
    assert_eq!(authed.status, 200);
    assert_eq!(
        authed.json()?,
        serde_json::json!({ "sub": "user-42", "role": "operator" })
    );

    // ResponseCacheLayer: first request MISS (calls = 1), second request HIT (calls stays 1).
    let miss = send_http(addr, "GET", "/api/edge/cached", &[], b"").await?;
    assert_eq!(miss.status, 200);
    assert_eq!(miss.header("x-nestjx-cache"), Some("MISS"));
    assert_eq!(miss.json()?["calls"], 1);

    let hit = send_http(addr, "GET", "/api/edge/cached", &[], b"").await?;
    assert_eq!(hit.status, 200);
    assert_eq!(hit.header("x-nestjx-cache"), Some("HIT"));
    assert_eq!(hit.json()?["calls"], 1);
    assert_eq!(running.container().resolve::<CounterService>()?.count(), 1);

    // Per-route rate limit: 2 pass, 3rd returns 429.
    let r1 = send_http(addr, "GET", "/api/edge/limited", &[], b"").await?;
    assert_eq!(r1.status, 200);
    assert_eq!(r1.header("x-ratelimit-remaining"), Some("1"));
    let r2 = send_http(addr, "GET", "/api/edge/limited", &[], b"").await?;
    assert_eq!(r2.status, 200);
    assert_eq!(r2.header("x-ratelimit-remaining"), Some("0"));
    let r3 = send_http(addr, "GET", "/api/edge/limited", &[], b"").await?;
    assert_eq!(r3.status, 429);
    assert_eq!(r3.header("retry-after"), Some("1"));

    // Unlimited route stays 200.
    assert_eq!(
        send_http(addr, "GET", "/api/edge/unlimited", &[], b"")
            .await?
            .status,
        200
    );

    // Edge short-circuit metrics recorded all three layers.
    let prom = running.metrics().edge_prometheus();
    assert!(prom.contains("layer=\"jwt\""));
    assert!(prom.contains("layer=\"cache\""));
    assert!(prom.contains("layer=\"rate_limit\""));

    running.stop().await?;
    Ok(())
}

#[tokio::test]
async fn edge_cache_hit_with_gzip_compression_roundtrips_payload() -> TestResult {
    let app = NestJxApp::create::<EdgeModule>()?
        .edge_jwt(JwtConfig::hs256([9u8; 32], "nestjx-issuer", "nestjx-aud"))
        .edge_cache(CacheConfig {
            max_bytes: 1024 * 64,
        })
        .compression(CompressionConfig {
            encodings: vec![CompressionEncoding::Gzip],
            threshold: 1,
            level: 5,
        });

    let running = app.listen(localhost_ephemeral()).await?;
    let addr = running.address();

    let decode = |body: &[u8]| -> TestResult<serde_json::Value> {
        let mut decoder = GzDecoder::new(body);
        let mut decoded = String::new();
        decoder.read_to_string(&mut decoded)?;
        Ok(serde_json::from_str(&decoded)?)
    };

    let miss = send_http(
        addr,
        "GET",
        "/edge/cached",
        &[("Accept-Encoding", "gzip")],
        b"",
    )
    .await?;
    assert_eq!(miss.status, 200);
    assert_eq!(miss.header("x-nestjx-cache"), Some("MISS"));
    assert_eq!(miss.header("content-encoding"), Some("gzip"));
    let miss_json = decode(&miss.body)?;
    assert_eq!(miss_json["calls"], 1);

    let hit = send_http(
        addr,
        "GET",
        "/edge/cached",
        &[("Accept-Encoding", "gzip")],
        b"",
    )
    .await?;
    assert_eq!(hit.status, 200);
    assert_eq!(hit.header("x-nestjx-cache"), Some("HIT"));
    assert_eq!(hit.header("content-encoding"), Some("gzip"));
    assert_eq!(decode(&hit.body)?, miss_json);
    assert_eq!(running.container().resolve::<CounterService>()?.count(), 1);

    running.stop().await?;
    Ok(())
}

#[tokio::test]
async fn rejects_misconfigured_edge_routes_at_startup() -> TestResult {
    // EdgeModule has auth = true and cache_ttl_ms = 60_000 -> missing edge_jwt must fail.
    let err = NestJxApp::create::<EdgeModule>()?
        .listen(localhost_ephemeral())
        .await
        .err()
        .ok_or("expected missing JWT error")?;
    assert!(err.to_string().contains("JWT"));

    // With JWT configured but missing edge_cache -> must fail on cached route.
    let err = NestJxApp::create::<EdgeModule>()?
        .edge_jwt(JwtConfig::hs256([5u8; 32], "iss", "aud"))
        .listen(localhost_ephemeral())
        .await
        .err()
        .ok_or("expected missing cache error")?;
    assert!(err.to_string().contains("cache"));
    Ok(())
}
