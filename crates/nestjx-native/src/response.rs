use bytes::Bytes;
use http::{HeaderMap, HeaderValue, StatusCode, header};
use nestjx_core::Response;
use serde::Serialize;

use crate::error::HttpError;

/// JSON wrapper used for both request extraction (`FromRequest`) and response serialization (`IntoResponse`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Json<T>(pub T);

/// HTML response wrapper setting `content-type: text/html; charset=utf-8`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Html<T>(pub T);

/// Converts a handler return value into an HTTP [`Response`].
pub trait IntoResponse {
    fn into_response(self) -> Response;
}

impl IntoResponse for Response {
    fn into_response(self) -> Response {
        self
    }
}

impl IntoResponse for HttpError {
    fn into_response(self) -> Response {
        self.to_response()
    }
}

impl<T: Serialize> IntoResponse for Json<T> {
    fn into_response(self) -> Response {
        match serde_json::to_vec(&self.0) {
            Ok(bytes) => {
                let mut res = http::Response::new(Bytes::from(bytes));
                res.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("application/json"),
                );
                res
            }
            Err(_) => HttpError::internal().to_response(),
        }
    }
}

impl IntoResponse for Html<String> {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(Bytes::from(self.0));
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        res
    }
}

impl IntoResponse for Html<&'static str> {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(Bytes::from_static(self.0.as_bytes()));
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        res
    }
}

impl IntoResponse for String {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(Bytes::from(self));
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        res
    }
}

impl IntoResponse for &'static str {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(Bytes::from_static(self.as_bytes()));
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; charset=utf-8"),
        );
        res
    }
}

impl IntoResponse for Bytes {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(self);
        res.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/octet-stream"),
        );
        res
    }
}

impl IntoResponse for () {
    fn into_response(self) -> Response {
        http::Response::new(Bytes::new())
    }
}

impl IntoResponse for StatusCode {
    fn into_response(self) -> Response {
        let mut res = http::Response::new(Bytes::new());
        *res.status_mut() = self;
        res
    }
}

impl<T: IntoResponse> IntoResponse for (StatusCode, T) {
    fn into_response(self) -> Response {
        let (status, inner) = self;
        let mut res = inner.into_response();
        *res.status_mut() = status;
        res
    }
}

impl<T: IntoResponse> IntoResponse for (StatusCode, HeaderMap, T) {
    fn into_response(self) -> Response {
        let (status, headers, inner) = self;
        let mut res = inner.into_response();
        *res.status_mut() = status;
        for (name, value) in headers {
            if let Some(name) = name {
                res.headers_mut().append(name, value);
            }
        }
        res
    }
}

impl<T: IntoResponse, E: IntoResponse> IntoResponse for Result<T, E> {
    fn into_response(self) -> Response {
        match self {
            Ok(ok) => ok.into_response(),
            Err(err) => err.into_response(),
        }
    }
}
