use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use bytes::Bytes;
use dashmap::DashMap;
use http::{HeaderMap, HeaderValue, Method, StatusCode, header};
use nestjx_core::{HttpRequest, HttpResponse, ResponseBody, RouteMeta};

use crate::{CLAIMS_HEADER, EdgeDecision, EdgeLayer};

const CACHE: &str = "x-nestjx-cache";

#[derive(Debug, Hash, PartialEq, Eq)]
struct Key {
    method: Method,
    host: Vec<u8>,
    target: String,
    encoding: Option<Vec<u8>>,
}

impl Key {
    fn for_request(req: &HttpRequest, meta: &RouteMeta) -> Option<Self> {
        if meta.cache_ttl_ms? == 0
            || !matches!(req.method, Method::GET | Method::HEAD)
            || !req.body.is_empty()
            || req.headers.keys().any(|name| {
                matches!(
                    name.as_str(),
                    "authorization"
                        | "proxy-authorization"
                        | "cookie"
                        | "range"
                        | "cache-control"
                        | "pragma"
                        | "origin"
                        | CLAIMS_HEADER
                ) || name.as_str().starts_with("if-")
            })
        {
            return None;
        }
        let mut encodings = req.headers.get_all(header::ACCEPT_ENCODING).iter();
        let encoding = encodings.next().map(|v| v.as_bytes().to_vec());
        if encodings.next().is_some() {
            return None;
        }
        Some(Self {
            method: req.method.clone(),
            host: req.headers.get(header::HOST)?.as_bytes().to_vec(),
            target: req.uri.path_and_query()?.as_str().to_owned(),
            encoding,
        })
    }
}

struct Entry {
    headers: HeaderMap,
    body: Bytes,
    expires: Instant,
    size: usize,
}

#[derive(Default)]
struct Budget {
    used: usize,
    fifo: VecDeque<Arc<Key>>,
}

/// Only explicitly public, route-opted-in responses are eligible for shared caching.
#[expect(missing_debug_implementations, reason = "cached payloads are private")]
pub struct ResponseCacheLayer {
    max_bytes: usize,
    entries: DashMap<Arc<Key>, Entry>,
    budget: Mutex<Budget>,
}

impl ResponseCacheLayer {
    pub fn new(max_bytes: usize) -> Result<Self, &'static str> {
        if max_bytes == 0 {
            return Err("cache.maxBytes must be positive");
        }
        Ok(Self {
            max_bytes,
            entries: DashMap::new(),
            budget: Mutex::default(),
        })
    }

    fn store(&self, key: Key, ttl: Duration, headers: &HeaderMap, body: &Bytes) {
        let size = size_of::<Entry>()
            + size_of::<Key>()
            + key.method.as_str().len()
            + key.target.len()
            + key.host.len()
            + key.encoding.as_ref().map_or(0, Vec::len)
            + body.len()
            + headers
                .iter()
                .map(|(name, value)| {
                    size_of_val(name) + size_of_val(value) + name.as_str().len() + value.len()
                })
                .sum::<usize>();
        if size > self.max_bytes {
            return;
        }
        let now = Instant::now();
        let Some(expires) = now.checked_add(ttl) else {
            return;
        };
        // Serialize eviction and insertion as one budget change. Hits only take a shard read lock.
        let Ok(mut budget) = self.budget.lock() else {
            return;
        };
        // Concurrent misses may complete after another request has populated the same key.
        if self
            .entries
            .get(&key)
            .is_some_and(|entry| entry.expires > now)
        {
            return;
        }
        if let Some((_, old)) = self.entries.remove(&key) {
            budget.used -= old.size;
            budget.fifo.retain(|item| **item != key);
        }
        while budget.used > self.max_bytes - size {
            let Some(first) = budget.fifo.pop_front() else {
                return;
            };
            if let Some((_, old)) = self.entries.remove(&first) {
                budget.used -= old.size;
            }
        }
        let key = Arc::new(key);
        budget.fifo.push_back(key.clone());
        budget.used += size;
        self.entries.insert(
            key,
            Entry {
                headers: headers.clone(),
                body: Bytes::copy_from_slice(body),
                expires,
                size,
            },
        );
    }
}

impl EdgeLayer for ResponseCacheLayer {
    fn on_request(&self, req: &mut HttpRequest, meta: &RouteMeta) -> EdgeDecision {
        let Some(key) = Key::for_request(req, meta) else {
            return EdgeDecision::Continue;
        };
        if let Some(entry) = self.entries.get(&key)
            && entry.expires > Instant::now()
        {
            let mut res = HttpResponse::new(ResponseBody::Buffered(entry.body.clone()));
            *res.headers_mut() = entry.headers.clone();
            res.headers_mut()
                .insert(CACHE, HeaderValue::from_static("HIT"));
            return EdgeDecision::ShortCircuit(res);
        }
        EdgeDecision::Continue
    }

    fn on_response(&self, req: &HttpRequest, res: &mut HttpResponse, meta: &RouteMeta) {
        let Some(key) = Key::for_request(req, meta) else {
            return;
        };
        let ResponseBody::Buffered(body) = res.body() else {
            return;
        };
        if res.status() != StatusCode::OK
            || res.headers().iter().any(|(name, value)| {
                matches!(
                    name.as_str(),
                    "set-cookie"
                        | "cache-control"
                        | "expires"
                        | "pragma"
                        | "content-range"
                        | "x-request-id"
                        | "connection"
                ) || (name == header::VARY
                    && !value.as_bytes().eq_ignore_ascii_case(b"accept-encoding"))
            })
        {
            return;
        }
        self.store(
            key,
            Duration::from_millis(meta.cache_ttl_ms.unwrap_or_default()),
            res.headers(),
            body,
        );
        res.headers_mut()
            .insert(CACHE, HeaderValue::from_static("MISS"));
    }
}
