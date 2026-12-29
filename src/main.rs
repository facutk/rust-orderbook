mod math;

use std::path::PathBuf;

use axum::{Json, Router, routing::get};
use math::sum;
use serde_json::{Value, json};
use tower_http::services::ServeDir;

async fn status() -> Json<Value> {
    Json(json!({ "status": "ok" }))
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

fn app() -> Router {
    Router::new()
        .route("/status", get(status))
        .fallback_service(ServeDir::new(dist_dir()))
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
