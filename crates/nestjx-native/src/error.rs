use std::fmt;

use bytes::Bytes;
use http::{HeaderValue, StatusCode, header};
use nestjx_core::Response;
use serde::Serialize;
use thiserror::Error;

/// Errors returned during application bootstrap, route/edge configuration, or server shutdown.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("dependency injection error: {0}")]
    Di(#[from] nestjx_di::DiError),
    #[error("HTTP server error: {0}")]
    Http(#[from] nestjx_core::Error),
    #[error("invalid application configuration: {0}")]
    Config(String),
}

/// NestJS-compatible error message payload (either a single string or a list of validation errors).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum ErrorMessage {
    Single(String),
    Multiple(Vec<String>),
}

impl fmt::Display for ErrorMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Single(msg) => f.write_str(msg),
            Self::Multiple(msgs) => f.write_str(&msgs.join("; ")),
        }
    }
}

/// Typed HTTP error that serializes to a NestJS-compatible JSON response.
///
/// Format: `{ "statusCode": 404, "message": "Item not found", "error": "Not Found" }`.
/// Never exposes internal stack traces or panic details.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpError {
    status: StatusCode,
    message: ErrorMessage,
    error: Option<&'static str>,
}

impl HttpError {
    /// Creates an HTTP error with the given status code and message.
    #[must_use]
    pub fn new(status: StatusCode, message: impl Into<String>) -> Self {
        Self {
            status,
            message: ErrorMessage::Single(message.into()),
            error: status.canonical_reason(),
        }
    }

    /// Creates a `400 Bad Request` error with a single message.
    #[must_use]
    pub fn bad_request(message: impl Into<String>) -> Self {
        Self::new(StatusCode::BAD_REQUEST, message)
    }

    /// Creates a `400 Bad Request` validation error with one or more constraint messages.
    #[must_use]
    pub fn validation(messages: Vec<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: ErrorMessage::Multiple(messages),
            error: Some("Bad Request"),
        }
    }

    /// Creates a `401 Unauthorized` error.
    #[must_use]
    pub fn unauthorized(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNAUTHORIZED, message)
    }

    /// Creates a `403 Forbidden` error.
    #[must_use]
    pub fn forbidden(message: impl Into<String>) -> Self {
        Self::new(StatusCode::FORBIDDEN, message)
    }

    /// Creates a `404 Not Found` error.
    #[must_use]
    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(StatusCode::NOT_FOUND, message)
    }

    /// Creates a `415 Unsupported Media Type` error.
    #[must_use]
    pub fn unsupported_media_type(message: impl Into<String>) -> Self {
        Self::new(StatusCode::UNSUPPORTED_MEDIA_TYPE, message)
    }

    /// Creates a generic `500 Internal Server Error` without leaking internal details.
    #[must_use]
    pub fn internal() -> Self {
        Self::new(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
    }

    /// Returns the HTTP status code of this error.
    #[must_use]
    pub fn status(&self) -> StatusCode {
        self.status
    }

    /// Returns the structured error message.
    #[must_use]
    pub fn message(&self) -> &ErrorMessage {
        &self.message
    }

    /// Serializes the error into a `nestjx_core::Response`.
    #[must_use]
    pub fn to_response(&self) -> Response {
        #[derive(Serialize)]
        struct ErrorBody<'a> {
            #[serde(rename = "statusCode")]
            status_code: u16,
            message: &'a ErrorMessage,
            #[serde(skip_serializing_if = "Option::is_none")]
            error: Option<&'static str>,
        }

        let payload = ErrorBody {
            status_code: self.status.as_u16(),
            message: &self.message,
            error: self.error,
        };

        let body = serde_json::to_vec(&payload).map_or_else(
            |_| Bytes::from_static(br#"{"statusCode":500,"message":"Internal server error"}"#),
            Bytes::from,
        );

        let mut res = http::Response::new(body);
        *res.status_mut() = self.status;
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        res
    }
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.status.as_u16(), self.message)
    }
}

impl std::error::Error for HttpError {}
