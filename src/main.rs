mod math;

use std::path::PathBuf;

use axum::{
    Json, Router,
    http::{HeaderValue, header},
    response::IntoResponse,
    routing::get,
};
use math::sum;
use serde_json::json;
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeader,
};

async fn status() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "status": "ok" })),
    )
}

fn dist_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("FRONTEND_DIST") {
        return PathBuf::from(dir);
    }

    let cwd = PathBuf::from("frontend/dist");
    if cwd.exists() {
        return cwd;
    }

    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("frontend/dist")
}

fn with_cache_control<S>(
    service: S,
    cache_control: &'static str,
) -> SetResponseHeader<S, HeaderValue> {
    SetResponseHeader::overriding(
        service,
        header::CACHE_CONTROL,
        HeaderValue::from_static(cache_control),
    )
}

fn app() -> Router {
    let dist = dist_dir();

    let index = with_cache_control(ServeFile::new(dist.join("index.html")), "no-cache");
    let assets = with_cache_control(
        ServeDir::new(dist.join("assets")),
        "public, max-age=31536000, immutable",
    );
    let fallback = with_cache_control(ServeDir::new(dist), "no-cache");

    Router::new()
        .route("/status", get(status))
        .route_service("/", index)
        .nest_service("/assets", assets)
        .fallback_service(fallback)
}

#[tokio::main]
async fn main() {
    let a = rand::random_range(1..=100);
    let b = rand::random_range(1..=100);
    println!("Hello, world! {a} + {b} = {}", sum(a, b));

    let addr = std::env::var("BIND_ADDR").unwrap_or_else(|_| "127.0.0.1:3000".to_string());
    let listener = tokio::net::TcpListener::bind(&addr)
        .await
        .unwrap_or_else(|e| panic!("failed to bind {addr}: {e}"));
    println!("Listening on http://{addr}");
    println!("UI: http://{addr}/");
    axum::serve(listener, app()).await.expect("server error");
}
