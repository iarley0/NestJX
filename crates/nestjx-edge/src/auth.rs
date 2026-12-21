use http::{HeaderValue, StatusCode, header};
use jsonwebtoken::{Algorithm, DecodingKey, Validation, decode};
use nestjx_core::{HttpRequest, HttpResponse, ResponseBody, RouteMeta};

use crate::{EdgeDecision, EdgeLayer};

pub const CLAIMS_HEADER: &str = "x-nestjx-auth-claims";

#[expect(missing_debug_implementations, reason = "contains a verification key")]
pub struct JwtAuthLayer {
    key: DecodingKey,
    validation: Validation,
}

impl JwtAuthLayer {
    pub fn new(
        algorithm: &str,
        key: &[u8],
        issuer: &str,
        audience: &str,
    ) -> Result<Self, &'static str> {
        if issuer.is_empty() || audience.is_empty() {
            return Err("JWT issuer and audience must be nonempty");
        }
        let (algorithm, key) = match algorithm {
            "HS256" if key.len() >= 32 => (Algorithm::HS256, DecodingKey::from_secret(key)),
            "HS256" => return Err("HS256 requires at least 32 secret bytes"),
            "RS256" => (Algorithm::RS256, DecodingKey::from_rsa_pem(key)),
            "EdDSA" => (Algorithm::EdDSA, DecodingKey::from_ed_pem(key)),
            _ => return Err("JWT algorithm must be HS256, RS256 or EdDSA"),
        };
        let key = key.map_err(|_| "Invalid JWT verification key")?;
        let mut validation = Validation::new(algorithm);
        validation.leeway = 0;
        validation.reject_tokens_expiring_in_less_than = 1;
        validation.validate_nbf = true;
        validation.set_required_spec_claims(&["exp", "iss", "aud"]);
        validation.set_issuer(&[issuer]);
        validation.set_audience(&[audience]);
        Ok(Self { key, validation })
    }

    fn verified_payload(&self, req: &HttpRequest) -> Option<HeaderValue> {
        let (scheme, token) = req
            .headers
            .get(header::AUTHORIZATION)?
            .to_str()
            .ok()?
            .split_once(' ')?;
        if !scheme.eq_ignore_ascii_case("Bearer") {
            return None;
        }
        let data = decode::<serde_json::Value>(token, &self.key, &self.validation).ok()?;
        data.claims.get("iss")?.as_str()?;
        // Preserve the verified base64url payload across the byte-oriented header bridge.
        HeaderValue::from_str(token.split('.').nth(1)?).ok()
    }
}

impl EdgeLayer for JwtAuthLayer {
    fn on_request(&self, req: &mut HttpRequest, meta: &RouteMeta) -> EdgeDecision {
        req.headers.remove(CLAIMS_HEADER);
        if meta.auth == Some(false) {
            return EdgeDecision::Continue;
        }
        if let Some(payload) = self.verified_payload(req) {
            req.headers.insert(CLAIMS_HEADER, payload);
            return EdgeDecision::Continue;
        }
        let mut res = HttpResponse::new(ResponseBody::Buffered(Default::default()));
        *res.status_mut() = StatusCode::UNAUTHORIZED;
        res.headers_mut()
            .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        EdgeDecision::ShortCircuit(res)
    }
}
