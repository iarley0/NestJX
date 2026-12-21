use crate::{EdgeDecision, EdgeLayer};
use dashmap::DashMap;
use http::{Method, StatusCode, header};
use nestjx_core::{HttpRequest, HttpResponse, ResponseBody, RouteMeta};
use std::time::Instant;

pub const REMAINING_HEADER: &str = "x-nestjx-rate-remaining";
const TOKEN: u128 = 1_000_000_000;

#[derive(Debug)]
struct Bucket {
    capacity: u128,
    balance: u128,
    per_second: u32,
    last: Instant,
}

impl Bucket {
    fn take(&mut self, now: Instant) -> Option<u32> {
        let refill = now.duration_since(self.last).as_nanos() * u128::from(self.per_second);
        self.last = now;
        self.balance = self.capacity.min(self.balance + refill);
        self.balance = self.balance.checked_sub(TOKEN)?;
        u32::try_from(self.balance / TOKEN).ok()
    }
}

/// Keys are registered at startup, never derived from unbounded client input.
#[derive(Debug, Default)]
pub struct RateLimitLayer {
    buckets: DashMap<Option<(Method, String)>, Bucket>,
}

impl RateLimitLayer {
    pub fn register(
        &mut self,
        route: Option<(Method, String)>,
        capacity: u32,
        refill_per_second: u32,
    ) -> Result<(), &'static str> {
        if capacity == 0 || refill_per_second == 0 {
            return Err("Rate limit capacity and refillPerSecond must be positive");
        }
        let capacity = u128::from(capacity) * TOKEN;
        self.buckets.insert(
            route,
            Bucket {
                capacity,
                balance: capacity,
                per_second: refill_per_second,
                last: Instant::now(),
            },
        );
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.buckets.is_empty()
    }
}

impl EdgeLayer for RateLimitLayer {
    fn on_request(&self, req: &mut HttpRequest, meta: &RouteMeta) -> EdgeDecision {
        let key = match meta.rate_limit {
            Some(false) => return EdgeDecision::Continue,
            Some(true) => Some((req.method.clone(), req.route.pattern.clone())),
            None => None,
        };
        let Some(mut bucket) = self.buckets.get_mut(&key) else {
            return EdgeDecision::Continue;
        };
        if let Some(remaining) = bucket.take(Instant::now()) {
            req.headers.insert(REMAINING_HEADER, remaining.into());
            return EdgeDecision::Continue;
        }
        let mut res = HttpResponse::new(ResponseBody::Buffered(Default::default()));
        *res.status_mut() = StatusCode::TOO_MANY_REQUESTS;
        res.headers_mut()
            .insert("x-ratelimit-remaining", 0u32.into());
        // Integer refill rates restore at least one token within a second.
        res.headers_mut().insert(header::RETRY_AFTER, 1u32.into());
        EdgeDecision::ShortCircuit(res)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn burst_then_fractional_refill_is_capped() {
        let start = Instant::now();
        let mut bucket = Bucket {
            capacity: 2 * TOKEN,
            balance: 2 * TOKEN,
            per_second: 2,
            last: start,
        };
        assert_eq!(bucket.take(start), Some(1));
        assert_eq!(bucket.take(start), Some(0));
        assert_eq!(bucket.take(start + Duration::from_millis(499)), None);
        assert_eq!(bucket.take(start + Duration::from_millis(500)), Some(0));
        assert_eq!(bucket.take(start + Duration::from_secs(30)), Some(1));
    }
}
