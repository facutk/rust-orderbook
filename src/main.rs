mod math;

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use math::sum;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeader,
};

#[derive(Clone, Default)]
struct AppState {
    messages: Arc<Mutex<Vec<Message>>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Message {
    email: String,
    message: String,
}

async fn status() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "status": "ok" })),
    )
}

async fn create_message(
    State(state): State<AppState>,
    Json(payload): Json<Message>,
) -> Result<(StatusCode, Json<Message>), (StatusCode, Json<serde_json::Value>)> {
    let email = payload.email.trim();
    let message = payload.message.trim();

    if email.is_empty() || message.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "email and message are required" })),
        ));
    }

    let stored = Message {
        email: email.to_string(),
        message: message.to_string(),
    };

    state
        .messages
        .lock()
        .expect("messages mutex poisoned")
        .push(stored.clone());

    println!("New message from {}: {}", stored.email, stored.message);

    Ok((StatusCode::CREATED, Json(stored)))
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
        .route("/api/message", post(create_message))
        .route_service("/", index)
        .nest_service("/assets", assets)
        .fallback_service(fallback)
        .with_state(AppState::default())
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
