mod math;

use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::State,
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{get, post},
};
use math::sum;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::broadcast;
use tokio_stream::{StreamExt, wrappers::BroadcastStream};
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeader,
};

#[derive(Clone)]
struct AppState {
    messages: Arc<Mutex<Vec<Message>>>,
    next_id: Arc<AtomicU64>,
    tx: broadcast::Sender<Message>,
}

impl AppState {
    fn new() -> Self {
        let (tx, _) = broadcast::channel(100);

        Self {
            messages: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
            tx,
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
struct NewMessage {
    email: String,
    message: String,
}

#[derive(Clone, Debug, Serialize)]
struct Message {
    id: u64,
    email: String,
    message: String,
    created_at: u64,
}

fn current_time_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is before UNIX_EPOCH")
        .as_millis() as u64
}

async fn status() -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({ "status": "ok" })),
    )
}

async fn list_messages(State(state): State<AppState>) -> impl IntoResponse {
    let messages = state
        .messages
        .lock()
        .expect("messages mutex poisoned")
        .clone();

    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(messages),
    )
}

async fn create_message(
    State(state): State<AppState>,
    Json(payload): Json<NewMessage>,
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
        id: state.next_id.fetch_add(1, Ordering::Relaxed),
        email: email.to_string(),
        message: message.to_string(),
        created_at: current_time_millis(),
    };

    state
        .messages
        .lock()
        .expect("messages mutex poisoned")
        .push(stored.clone());

    let _ = state.tx.send(stored.clone());

    println!("New message from {}: {}", stored.email, stored.message);

    Ok((StatusCode::CREATED, Json(stored)))
}

async fn events(State(state): State<AppState>) -> impl IntoResponse {
    let rx = state.tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|result| match result {
        Ok(message) => {
            let event = Event::default()
                .id(message.id.to_string())
                .json_data(&message)
                .expect("message should serialize to JSON");

            Some(Ok::<Event, Infallible>(event))
        }
        Err(_) => None,
    });

    (
        [(HeaderName::from_static("x-accel-buffering"), "no")],
        Sse::new(stream).keep_alive(KeepAlive::default()),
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
        .route("/api/messages", get(list_messages))
        .route("/api/message", post(create_message))
        .route("/api/events", get(events))
        .route_service("/", index)
        .nest_service("/assets", assets)
        .fallback_service(fallback)
        .with_state(AppState::new())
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
