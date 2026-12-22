use std::{
    any::type_name,
    collections::{BTreeMap, HashMap},
    fmt,
};

use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use http::header;
use nestjx_core::HttpRequest;
use nestjx_edge::CLAIMS_HEADER;
use serde::de::{
    self, DeserializeOwned, Deserializer, IntoDeserializer, MapAccess, SeqAccess, Visitor,
};

use crate::{error::HttpError, openapi::OperationMeta, response::Json};

/// Validation hook invoked automatically by [`Json<T>`] after JSON deserialization.
pub trait Validate {
    fn validate(&self) -> Result<(), Vec<String>> {
        Ok(())
    }
}

impl Validate for serde_json::Value {}
impl Validate for String {}
impl Validate for u8 {}
impl Validate for u16 {}
impl Validate for u32 {}
impl Validate for u64 {}
impl Validate for usize {}
impl Validate for i8 {}
impl Validate for i16 {}
impl Validate for i32 {}
impl Validate for i64 {}
impl Validate for isize {}
impl Validate for bool {}

impl<T: Validate> Validate for Vec<T> {
    fn validate(&self) -> Result<(), Vec<String>> {
        let mut errors = Vec::new();
        for item in self {
            if let Err(mut item_errors) = item.validate() {
                errors.append(&mut item_errors);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

impl<T: Validate> Validate for Option<T> {
    fn validate(&self) -> Result<(), Vec<String>> {
        if let Some(inner) = self {
            inner.validate()
        } else {
            Ok(())
        }
    }
}

/// Extractor that reads only request metadata (route params, query string, headers).
pub trait FromRequestParts: Sized {
    fn from_request_parts(req: &HttpRequest) -> Result<Self, HttpError>;

    fn describe_openapi(_op: &mut OperationMeta) {}
}

/// Extractor that reads request parts and/or body.
pub trait FromRequest: Sized {
    fn from_request(req: &HttpRequest) -> Result<Self, HttpError>;

    fn describe_openapi(_op: &mut OperationMeta) {}
}

impl<T: FromRequestParts> FromRequest for T {
    fn from_request(req: &HttpRequest) -> Result<Self, HttpError> {
        Self::from_request_parts(req)
    }

    fn describe_openapi(op: &mut OperationMeta) {
        <Self as FromRequestParts>::describe_openapi(op);
    }
}

impl FromRequest for HttpRequest {
    fn from_request(req: &HttpRequest) -> Result<Self, HttpError> {
        Ok(req.clone())
    }
}

/// Extracts and percent-decodes matched route path parameter(s).
///
/// Supports single scalar parameters (`Path<u64>`, `Path<i64>`, `Path<String>`)
/// as well as multi-parameter `serde::Deserialize` structs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Path<T>(pub T);

impl<T: DeserializeOwned> FromRequestParts for Path<T> {
    fn from_request_parts(req: &HttpRequest) -> Result<Self, HttpError> {
        let deserializer = PathDeserializer {
            params: &req.route.params,
        };
        T::deserialize(deserializer)
            .map(Self)
            .map_err(|err| HttpError::bad_request(err.message))
    }

    fn describe_openapi(op: &mut OperationMeta) {
        let ty = type_name::<T>();
        let schema_type = if matches!(
            ty,
            "u8" | "u16"
                | "u32"
                | "u64"
                | "u128"
                | "usize"
                | "i8"
                | "i16"
                | "i32"
                | "i64"
                | "i128"
                | "isize"
        ) {
            "integer"
        } else {
            "string"
        };
        op.path_param_types.push(schema_type.to_owned());
    }
}

/// Extracts typed query string parameters with strict duplicate-key detection for scalar fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Query<T>(pub T);

impl<T: DeserializeOwned> FromRequestParts for Query<T> {
    fn from_request_parts(req: &HttpRequest) -> Result<Self, HttpError> {
        let raw_query = req.uri.query().unwrap_or("");
        let parsed = parse_query_pairs(raw_query)?;
        let deserializer = QueryDeserializer { map: &parsed };
        T::deserialize(deserializer)
            .map(Self)
            .map_err(|err| HttpError::bad_request(err.message))
    }
}

impl<T: DeserializeOwned + Validate> FromRequest for Json<T> {
    fn from_request(req: &HttpRequest) -> Result<Self, HttpError> {
        let Some(content_type) = req.headers.get(header::CONTENT_TYPE) else {
            return Err(HttpError::unsupported_media_type(
                "Content-Type must be application/json",
            ));
        };
        let Ok(content_type) = content_type.to_str() else {
            return Err(HttpError::unsupported_media_type(
                "Content-Type must be application/json",
            ));
        };
        if !is_json_content_type(content_type) {
            return Err(HttpError::unsupported_media_type(
                "Content-Type must be application/json",
            ));
        }
        let parsed: T = serde_json::from_slice(&req.body)
            .map_err(|err| HttpError::bad_request(err.to_string()))?;
        if let Err(messages) = parsed.validate() {
            return Err(HttpError::validation(messages));
        }
        Ok(Self(parsed))
    }

    fn describe_openapi(op: &mut OperationMeta) {
        op.has_json_body = true;
    }
}

/// Extracts verified JWT claims injected by `nestjx-edge`'s `JwtAuthLayer` in `x-nestjx-auth-claims`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthClaims<T = serde_json::Value>(pub T);

impl<T: DeserializeOwned> FromRequestParts for AuthClaims<T> {
    fn from_request_parts(req: &HttpRequest) -> Result<Self, HttpError> {
        let Some(raw) = req.headers.get(CLAIMS_HEADER) else {
            return Err(HttpError::unauthorized("Missing authentication claims"));
        };
        let Ok(raw_str) = raw.to_str() else {
            return Err(HttpError::unauthorized("Invalid authentication claims"));
        };
        let decoded = URL_SAFE_NO_PAD
            .decode(raw_str.as_bytes())
            .map_err(|_| HttpError::unauthorized("Invalid authentication claims"))?;
        let claims: T = serde_json::from_slice(&decoded)
            .map_err(|_| HttpError::unauthorized("Invalid authentication claims"))?;
        Ok(Self(claims))
    }

    fn describe_openapi(op: &mut OperationMeta) {
        op.requires_auth = true;
    }
}

fn is_json_content_type(raw: &str) -> bool {
    let media_type = raw.split(';').next().unwrap_or("").trim();
    media_type.eq_ignore_ascii_case("application/json")
        || media_type
            .to_ascii_lowercase()
            .strip_prefix("application/")
            .is_some_and(|sub| sub.ends_with("+json"))
}

#[derive(Clone, Copy)]
enum PlusMode {
    Literal,
    Space,
}

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode(input: &str, plus_mode: PlusMode) -> Result<String, HttpError> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' if matches!(plus_mode, PlusMode::Space) => {
                out.push(b' ');
                i += 1;
            }
            b'%' => {
                let (Some(&hi), Some(&lo)) = (bytes.get(i + 1), bytes.get(i + 2)) else {
                    return Err(HttpError::bad_request("Invalid percent-encoding"));
                };
                let (Some(hi), Some(lo)) = (hex_value(hi), hex_value(lo)) else {
                    return Err(HttpError::bad_request("Invalid percent-encoding"));
                };
                out.push((hi << 4) | lo);
                i += 3;
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| HttpError::bad_request("Invalid UTF-8 in URL parameter"))
}

fn parse_query_pairs(raw: &str) -> Result<BTreeMap<String, Vec<String>>, HttpError> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if raw.is_empty() {
        return Ok(map);
    }
    for segment in raw.split('&') {
        if segment.is_empty() {
            continue;
        }
        let (raw_key, raw_value) = segment.split_once('=').unwrap_or((segment, ""));
        let key = percent_decode(raw_key, PlusMode::Space)?;
        let value = percent_decode(raw_value, PlusMode::Space)?;
        map.entry(key).or_default().push(value);
    }
    Ok(map)
}

#[derive(Debug)]
struct ExtractDeError {
    message: String,
}

impl ExtractDeError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for ExtractDeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ExtractDeError {}

impl de::Error for ExtractDeError {
    fn custom<T: fmt::Display>(msg: T) -> Self {
        Self::new(msg.to_string())
    }
}

const NUMERIC_ERROR: &str = "Validation failed (numeric string is expected)";

struct ScalarValueDeserializer {
    value: String,
}

impl ScalarValueDeserializer {
    fn parse_int<T: std::str::FromStr>(&self) -> Result<T, ExtractDeError> {
        self.value
            .parse::<T>()
            .map_err(|_| ExtractDeError::new(NUMERIC_ERROR))
    }
}

impl<'de> Deserializer<'de> for ScalarValueDeserializer {
    type Error = ExtractDeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_string(self.value)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.value.as_str() {
            "true" | "1" => visitor.visit_bool(true),
            "false" | "0" => visitor.visit_bool(false),
            _ => Err(ExtractDeError::new(
                "Validation failed (boolean string is expected)",
            )),
        }
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_i8(self.parse_int()?)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_i16(self.parse_int()?)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_i32(self.parse_int()?)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_i64(self.parse_int()?)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_i128(self.parse_int()?)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u8(self.parse_int()?)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u16(self.parse_int()?)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u32(self.parse_int()?)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u64(self.parse_int()?)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_u128(self.parse_int()?)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let val = self
            .value
            .parse::<f32>()
            .map_err(|_| ExtractDeError::new(NUMERIC_ERROR))?;
        visitor.visit_f32(val)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let val = self
            .value
            .parse::<f64>()
            .map_err(|_| ExtractDeError::new(NUMERIC_ERROR))?;
        visitor.visit_f64(val)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let mut chars = self.value.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => visitor.visit_char(c),
            _ => Err(ExtractDeError::new(
                "Validation failed (single character is expected)",
            )),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_str(&self.value)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_string(self.value)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_newtype_struct(self)
    }

    serde::forward_to_deserialize_any! {
        bytes byte_buf unit unit_struct seq tuple tuple_struct map struct enum identifier ignored_any
    }
}

struct PathDeserializer<'a> {
    params: &'a HashMap<String, String>,
}

impl<'a> PathDeserializer<'a> {
    fn single_decoded(&self) -> Result<ScalarValueDeserializer, ExtractDeError> {
        if self.params.len() != 1 {
            return Err(ExtractDeError::new("Expected a single path parameter"));
        }
        let Some(raw) = self.params.values().next() else {
            return Err(ExtractDeError::new("Missing path parameter"));
        };
        let value = percent_decode(raw, PlusMode::Literal)
            .map_err(|e| ExtractDeError::new(e.to_string()))?;
        Ok(ScalarValueDeserializer { value })
    }
}

impl<'de> Deserializer<'de> for PathDeserializer<'_> {
    type Error = ExtractDeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_any(visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_bool(visitor)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_i8(visitor)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_i16(visitor)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_i32(visitor)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_i64(visitor)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_i128(visitor)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_u8(visitor)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_u16(visitor)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_u32(visitor)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_u64(visitor)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_u128(visitor)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_f32(visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_f64(visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_char(visitor)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_str(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_string(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_decoded()?.deserialize_option(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.single_decoded()?
            .deserialize_newtype_struct(name, visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let mut decoded = Vec::with_capacity(self.params.len());
        for (k, v) in self.params {
            let val = percent_decode(v, PlusMode::Literal)
                .map_err(|e| ExtractDeError::new(e.to_string()))?;
            decoded.push((k.as_str(), val));
        }
        visitor.visit_map(PathMapAccess {
            iter: decoded.into_iter(),
            current_value: None,
        })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_map(visitor)
    }

    serde::forward_to_deserialize_any! {
        bytes byte_buf unit unit_struct seq tuple tuple_struct enum identifier ignored_any
    }
}

struct PathMapAccess<'a> {
    iter: std::vec::IntoIter<(&'a str, String)>,
    current_value: Option<String>,
}

impl<'de> MapAccess<'de> for PathMapAccess<'_> {
    type Error = ExtractDeError;

    fn next_key_seed<K: de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some((key, value)) = self.iter.next() else {
            return Ok(None);
        };
        self.current_value = Some(value);
        seed.deserialize(key.into_deserializer()).map(Some)
    }

    fn next_value_seed<V: de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        let Some(value) = self.current_value.take() else {
            return Err(ExtractDeError::new("Missing path value"));
        };
        seed.deserialize(ScalarValueDeserializer { value })
    }
}

struct QueryDeserializer<'a> {
    map: &'a BTreeMap<String, Vec<String>>,
}

impl<'de> Deserializer<'de> for QueryDeserializer<'_> {
    type Error = ExtractDeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.deserialize_map(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_map(QueryMapAccess {
            iter: self.map.iter(),
            current: None,
        })
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.deserialize_map(visitor)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple tuple_struct
        enum identifier ignored_any
    }
}

struct QueryMapAccess<'a> {
    iter: std::collections::btree_map::Iter<'a, String, Vec<String>>,
    current: Option<(&'a str, &'a [String])>,
}

impl<'de> MapAccess<'de> for QueryMapAccess<'_> {
    type Error = ExtractDeError;

    fn next_key_seed<K: de::DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        let Some((key, values)) = self.iter.next() else {
            return Ok(None);
        };
        self.current = Some((key.as_str(), values.as_slice()));
        seed.deserialize(key.as_str().into_deserializer()).map(Some)
    }

    fn next_value_seed<V: de::DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        let Some((key, values)) = self.current.take() else {
            return Err(ExtractDeError::new("Missing query value"));
        };
        seed.deserialize(QueryValuesDeserializer { key, values })
    }
}

struct QueryValuesDeserializer<'a> {
    key: &'a str,
    values: &'a [String],
}

impl<'a> QueryValuesDeserializer<'a> {
    fn single_scalar(&self) -> Result<ScalarValueDeserializer, ExtractDeError> {
        if self.values.len() > 1 {
            return Err(ExtractDeError::new(format!(
                "Duplicate query parameter: {}",
                self.key
            )));
        }
        let Some(first) = self.values.first() else {
            return Err(ExtractDeError::new(format!(
                "Missing query parameter: {}",
                self.key
            )));
        };
        Ok(ScalarValueDeserializer {
            value: first.clone(),
        })
    }
}

impl<'de> Deserializer<'de> for QueryValuesDeserializer<'_> {
    type Error = ExtractDeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_any(visitor)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_bool(visitor)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_i8(visitor)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_i16(visitor)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_i32(visitor)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_i64(visitor)
    }

    fn deserialize_i128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_i128(visitor)
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_u8(visitor)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_u16(visitor)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_u32(visitor)
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_u64(visitor)
    }

    fn deserialize_u128<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_u128(visitor)
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_f32(visitor)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_f64(visitor)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_char(visitor)
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_str(visitor)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.single_scalar()?.deserialize_string(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.values.is_empty() {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(QuerySeqAccess {
            iter: self.values.iter(),
        })
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        self.single_scalar()?
            .deserialize_newtype_struct(name, visitor)
    }

    serde::forward_to_deserialize_any! {
        bytes byte_buf unit unit_struct tuple tuple_struct map struct enum identifier ignored_any
    }
}

struct QuerySeqAccess<'a> {
    iter: std::slice::Iter<'a, String>,
}

impl<'de> SeqAccess<'de> for QuerySeqAccess<'_> {
    type Error = ExtractDeError;

    fn next_element_seed<T: de::DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        let Some(value) = self.iter.next() else {
            return Ok(None);
        };
        seed.deserialize(ScalarValueDeserializer {
            value: value.clone(),
        })
        .map(Some)
    }
}
