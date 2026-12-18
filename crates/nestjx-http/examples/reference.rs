use std::io;

use bytes::Bytes;
use http::{Method, header::CONTENT_TYPE};
use nestjx_core::{Limits, Response};
use nestjx_http::Server;
use nestjx_router::Router;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut router = Router::default();
    router.register(Method::GET, "/json")?;
    let limits = Limits {
        max_concurrent_requests: 256,
        ..Limits::default()
    };
    let server = Server::bind(([127, 0, 0, 1], 0).into(), limits, router, |_| async {
        let mut response = Response::new(Bytes::from_static(br#"{"message":"hello"}"#));
        response.headers_mut().insert(
            CONTENT_TYPE,
            http::HeaderValue::from_static("application/json; charset=utf-8"),
        );
        Ok(response)
    })
    .await?;
    println!("{}", server.address.port());
    io::stdin().read_line(&mut String::new())?;
    server.stop().await?;
    Ok(())
}
