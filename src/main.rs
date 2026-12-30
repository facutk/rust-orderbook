#[allow(dead_code)] // Some core helpers are used by tests or reserved for upcoming routes.
mod market;
mod math;

use std::{
    convert::Infallible,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    extract::{Path, Query, State},
    http::{HeaderName, HeaderValue, StatusCode, header},
    response::{
        IntoResponse,
        sse::{Event, KeepAlive, Sse},
    },
    routing::{delete, get, post},
};
use market::{
    Account, BookLevel, DEFAULT_INITIAL_USD_DOLLARS, DEFAULT_INITIAL_USD_UNITS, Market, MarketError,
    Order, OrderStatus, SATS_PER_BTC, Side, Trade, USD_UNITS_PER_USD,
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

const ORDERBOOK_DEPTH: usize = 20;
const RECENT_TRADES_LIMIT: usize = 50;
const MARKET_MAKER_EMAIL: &str = "market-maker@paper.local";
const FALLBACK_STARTING_PRICE_CENTS: i64 = 10_000_000;
const PRICE_FETCH_TIMEOUT_SECS: u64 = 3;

#[derive(Clone)]
struct AppState {
    messages: Arc<Mutex<Vec<Message>>>,
    next_id: Arc<AtomicU64>,
    tx: broadcast::Sender<Message>,
    market: Arc<Mutex<Market>>,
    market_tx: broadcast::Sender<MarketEvent>,
    market_seq: Arc<AtomicU64>,
    initial_btc_sats: i64,
    git_sha: String,
}

impl AppState {
    fn new(starting_price_cents: i64) -> Self {
        let (tx, _) = broadcast::channel(100);
        let (market_tx, _) = broadcast::channel(100);

        Self {
            messages: Arc::default(),
            next_id: Arc::new(AtomicU64::new(1)),
            tx,
            market: Arc::new(Mutex::new(seeded_market(starting_price_cents))),
            market_tx,
            market_seq: Arc::new(AtomicU64::new(0)),
            initial_btc_sats: initial_btc_sats_for_price(starting_price_cents),
            git_sha: git_sha_from_env(),
        }
    }
}

fn normalize_git_sha(raw: Option<String>) -> String {
    raw.map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "dev".to_string())
}

fn git_sha_from_env() -> String {
    normalize_git_sha(std::env::var("GIT_SHA").ok())
}

fn initial_btc_sats_for_price(starting_price_cents: i64) -> i64 {
    btc_sats_for_usd_cents(DEFAULT_INITIAL_USD_DOLLARS * 100, starting_price_cents)
}

fn btc_sats_for_usd_cents(usd_cents: i64, price_cents: i64) -> i64 {
    if usd_cents <= 0 || price_cents <= 0 {
        return 0;
    }

    let sats = i128::from(usd_cents) * i128::from(SATS_PER_BTC) / i128::from(price_cents);
    i64::try_from(sats).unwrap_or(i64::MAX)
}

fn seeded_level_quantity_sats(starting_price_cents: i64) -> i64 {
    // Each seeded level is 5% of the demo BTC equivalent. With 8 levels per
    // side, the visible book depth is roughly 40% of the starting balance.
    (initial_btc_sats_for_price(starting_price_cents) / 20).max(1)
}

fn seeded_quantity_bounds(base_sats: i64) -> (i64, i64) {
    let min = (base_sats.saturating_mul(3) / 5).max(1);
    let max = (base_sats.saturating_mul(7) / 5).max(min);
    (min, max)
}

fn jittered_level_quantity_sats(base_sats: i64) -> i64 {
    let (min, max) = seeded_quantity_bounds(base_sats);
    rand::random_range(min..=max)
}

fn seeded_market(starting_price_cents: i64) -> Market {
    let mut market = Market::new();
    let maker_usd = 10_000_000 * USD_UNITS_PER_USD;
    let maker_btc = 1_000 * market::SATS_PER_BTC;
    if market
        .ensure_account(MARKET_MAKER_EMAIL, maker_usd, maker_btc)
        .is_err()
    {
        return market;
    }

    let now = current_time_millis();
    let base_quantity_sats = seeded_level_quantity_sats(starting_price_cents);
    for level in 1..=8i64 {
        let offset_cents = level * 10_000;
        let _ = market.place_limit_order(
            MARKET_MAKER_EMAIL,
            Side::Buy,
            starting_price_cents - offset_cents,
            jittered_level_quantity_sats(base_quantity_sats),
            now,
        );
        let _ = market.place_limit_order(
            MARKET_MAKER_EMAIL,
            Side::Sell,
            starting_price_cents + offset_cents,
            jittered_level_quantity_sats(base_quantity_sats),
            now,
        );
    }

    market
}

#[derive(Deserialize)]
struct CoinbaseSpotResponse {
    data: CoinbaseSpotData,
}

#[derive(Deserialize)]
struct CoinbaseSpotData {
    amount: String,
}

async fn fetch_coinbase_btc_price_cents(client: &reqwest::Client) -> Option<i64> {
    let response = client
        .get("https://api.coinbase.com/v2/prices/BTC-USD/spot")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let body: CoinbaseSpotResponse = response.json().await.ok()?;
    parse_decimal_usd_to_cents(&body.data.amount).filter(|cents| *cents > 0)
}

async fn fetch_kraken_btc_price_cents(client: &reqwest::Client) -> Option<i64> {
    let response = client
        .get("https://api.kraken.com/0/public/Ticker?pair=XBTUSD")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    let body: serde_json::Value = response.json().await.ok()?;
    let ticker = body.get("result")?.as_object()?.values().next()?;
    let close = ticker.get("c")?.as_array()?.first()?.as_str()?;
    parse_decimal_usd_to_cents(close).filter(|cents| *cents > 0)
}

async fn resolve_starting_price_cents() -> (i64, &'static str) {
    if let Ok(raw) = std::env::var("STARTING_PRICE_CENTS") {
        match raw.trim().parse::<i64>() {
            Ok(cents) if cents > 0 => return (cents, "STARTING_PRICE_CENTS"),
            _ => eprintln!("Ignoring invalid STARTING_PRICE_CENTS={raw:?}"),
        }
    }

    if let Ok(raw) = std::env::var("STARTING_PRICE_USD") {
        match parse_decimal_usd_to_cents(&raw) {
            Some(cents) if cents > 0 => return (cents, "STARTING_PRICE_USD"),
            _ => eprintln!("Ignoring invalid STARTING_PRICE_USD={raw:?}"),
        }
    }

    let client = match reqwest::Client::builder()
        .timeout(Duration::from_secs(PRICE_FETCH_TIMEOUT_SECS))
        .user_agent("rust-orderbook/0.1")
        .build()
    {
        Ok(client) => client,
        Err(error) => {
            eprintln!("Could not create price-fetch HTTP client: {error}");
            return (FALLBACK_STARTING_PRICE_CENTS, "fallback");
        }
    };

    if let Some(cents) = fetch_coinbase_btc_price_cents(&client).await {
        return (cents, "Coinbase");
    }
    eprintln!("Coinbase price fetch failed; trying Kraken");

    if let Some(cents) = fetch_kraken_btc_price_cents(&client).await {
        return (cents, "Kraken");
    }
    eprintln!("Kraken price fetch failed; using fallback");

    (FALLBACK_STARTING_PRICE_CENTS, "fallback")
}

/// Parses a decimal USD string (e.g. "87123.456") into cents without floats.
fn parse_decimal_usd_to_cents(input: &str) -> Option<i64> {
    let trimmed = input.trim();
    let (whole_str, fraction_str) = match trimmed.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (trimmed, ""),
    };

    if whole_str.is_empty()
        || !whole_str.bytes().all(|byte| byte.is_ascii_digit())
        || !fraction_str.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }

    let whole: i64 = whole_str.parse().ok()?;
    let mut cents = whole.checked_mul(100)?;
    let fraction = fraction_str.as_bytes();

    if let Some(digit) = fraction.first() {
        cents = cents.checked_add(i64::from(digit - b'0') * 10)?;
    }
    if let Some(digit) = fraction.get(1) {
        cents = cents.checked_add(i64::from(digit - b'0'))?;
    }
    if fraction.get(2).is_some_and(|digit| *digit >= b'5') {
        cents = cents.checked_add(1)?;
    }

    Some(cents)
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

#[derive(Serialize)]
struct AccountResponse {
    email: String,
    available_usd_units: String,
    locked_usd_units: String,
    available_btc_sats: String,
    locked_btc_sats: String,
}

#[derive(Clone, Serialize)]
struct OrderResponse {
    id: u64,
    email: String,
    side: Side,
    price_cents: String,
    quantity_sats: String,
    remaining_sats: String,
    status: OrderStatus,
    created_at: u64,
}

#[derive(Clone, Serialize)]
struct TradeResponse {
    id: u64,
    price_cents: String,
    quantity_sats: String,
    buyer_email: String,
    seller_email: String,
    buyer_order_id: u64,
    seller_order_id: u64,
    created_at: u64,
}

#[derive(Clone, Serialize)]
struct BookLevelResponse {
    price_cents: String,
    quantity_sats: String,
}

#[derive(Serialize)]
struct OrderBookResponse {
    bids: Vec<BookLevelResponse>,
    asks: Vec<BookLevelResponse>,
    last_price_cents: Option<String>,
}

#[derive(Clone, Serialize)]
struct MarketEvent {
    seq: u64,
    bids: Vec<BookLevelResponse>,
    asks: Vec<BookLevelResponse>,
    last_price_cents: Option<String>,
    trades: Vec<TradeResponse>,
}

#[derive(Serialize)]
struct PlaceOrderResponse {
    order: OrderResponse,
    trades: Vec<TradeResponse>,
}

#[derive(Deserialize)]
struct AccountQuery {
    email: String,
}

#[derive(Deserialize)]
struct FaucetRequest {
    email: String,
}

#[derive(Deserialize)]
struct FundsRequest {
    email: String,
    #[serde(default)]
    usd_units: Option<String>,
    #[serde(default)]
    btc_sats: Option<String>,
}

fn default_order_type() -> String {
    "limit".to_string()
}

#[derive(Deserialize)]
struct NewOrderRequest {
    email: String,
    side: Side,
    #[serde(rename = "type", default = "default_order_type")]
    order_type: String,
    price_cents: String,
    quantity_sats: String,
}

#[derive(Debug)]
struct ApiError {
    status: StatusCode,
    message: String,
}

impl ApiError {
    fn bad_request(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::BAD_REQUEST,
            message: message.into(),
        }
    }
}

impl From<MarketError> for ApiError {
    fn from(error: MarketError) -> Self {
        let status = match error {
            MarketError::AccountNotFound(_) | MarketError::OrderNotFound(_) => StatusCode::NOT_FOUND,
            MarketError::SelfTrade | MarketError::HasOpenOrders => StatusCode::CONFLICT,
            _ => StatusCode::BAD_REQUEST,
        };

        let message = match &error {
            MarketError::InsufficientUsd { required, available } => format!(
                "insufficient USD: need {}, have {}",
                format_usd_units(*required),
                format_usd_units(*available)
            ),
            MarketError::InsufficientBtc { required, available } => format!(
                "insufficient BTC: need {}, have {}",
                format_btc_sats(*required),
                format_btc_sats(*available)
            ),
            _ => error.to_string(),
        };

        Self { status, message }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> axum::response::Response {
        (self.status, Json(json!({ "error": self.message }))).into_response()
    }
}

fn format_usd_units(units: i64) -> String {
    let whole = units / USD_UNITS_PER_USD;
    let fraction = units % USD_UNITS_PER_USD;
    if fraction == 0 {
        format!("${whole}")
    } else {
        let fraction = format!("{fraction:010}");
        format!("${whole}.{}", fraction.trim_end_matches('0'))
    }
}

fn format_btc_sats(sats: i64) -> String {
    let whole = sats / market::SATS_PER_BTC;
    let fraction = sats % market::SATS_PER_BTC;
    if fraction == 0 {
        format!("{whole} BTC")
    } else {
        let fraction = format!("{fraction:08}");
        format!("{whole}.{} BTC", fraction.trim_end_matches('0'))
    }
}

fn parse_int_field(value: &str, field: &str) -> Result<i64, ApiError> {
    value
        .trim()
        .parse::<i64>()
        .map_err(|_| ApiError::bad_request(format!("{field} must be an integer string")))
}

fn account_response(email: &str, account: &Account) -> AccountResponse {
    AccountResponse {
        email: email.trim().to_string(),
        available_usd_units: account.available_usd_units.to_string(),
        locked_usd_units: account.locked_usd_units.to_string(),
        available_btc_sats: account.available_btc_sats.to_string(),
        locked_btc_sats: account.locked_btc_sats.to_string(),
    }
}

fn order_response(order: &Order) -> OrderResponse {
    OrderResponse {
        id: order.id,
        email: order.email.clone(),
        side: order.side,
        price_cents: order.price_cents.to_string(),
        quantity_sats: order.quantity_sats.to_string(),
        remaining_sats: order.remaining_sats.to_string(),
        status: order.status,
        created_at: order.created_at,
    }
}

fn trade_response(trade: &Trade) -> TradeResponse {
    TradeResponse {
        id: trade.id,
        price_cents: trade.price_cents.to_string(),
        quantity_sats: trade.quantity_sats.to_string(),
        buyer_email: trade.buyer_email.clone(),
        seller_email: trade.seller_email.clone(),
        buyer_order_id: trade.buyer_order_id,
        seller_order_id: trade.seller_order_id,
        created_at: trade.created_at,
    }
}

fn book_level_response(level: BookLevel) -> BookLevelResponse {
    BookLevelResponse {
        price_cents: level.price_cents.to_string(),
        quantity_sats: level.quantity_sats.to_string(),
    }
}

fn book_parts(
    market: &Market,
) -> (Vec<BookLevelResponse>, Vec<BookLevelResponse>, Option<String>) {
    let snapshot = market.order_book_snapshot(ORDERBOOK_DEPTH);
    (
        snapshot.bids.into_iter().map(book_level_response).collect(),
        snapshot.asks.into_iter().map(book_level_response).collect(),
        market.last_price_cents().map(|price| price.to_string()),
    )
}

fn orderbook_response(market: &Market) -> OrderBookResponse {
    let (bids, asks, last_price_cents) = book_parts(market);
    OrderBookResponse {
        bids,
        asks,
        last_price_cents,
    }
}

fn snapshot_market_event(market: &Market) -> MarketEvent {
    let (bids, asks, last_price_cents) = book_parts(market);
    MarketEvent {
        seq: 0,
        bids,
        asks,
        last_price_cents,
        trades: market
            .recent_trades(RECENT_TRADES_LIMIT)
            .iter()
            .map(trade_response)
            .collect(),
    }
}

fn publish_market_event(state: &AppState, mut event: MarketEvent) {
    event.seq = state.market_seq.fetch_add(1, Ordering::Relaxed) + 1;
    let _ = state.market_tx.send(event);
}

fn current_time_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock is before UNIX_EPOCH")
        .as_millis() as u64
}

fn status_payload(git_sha: &str) -> serde_json::Value {
    json!({ "status": "ok", "git_sha": git_sha })
}

async fn status(State(state): State<AppState>) -> impl IntoResponse {
    (
        [(header::CACHE_CONTROL, "no-store")],
        Json(status_payload(&state.git_sha)),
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

async fn get_account(
    State(state): State<AppState>,
    Query(query): Query<AccountQuery>,
) -> Result<Json<AccountResponse>, ApiError> {
    let email = query.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let mut market = state.market.lock().expect("market mutex poisoned");
    let account = market.ensure_account(
        email,
        DEFAULT_INITIAL_USD_UNITS,
        state.initial_btc_sats,
    )?;

    Ok(Json(account_response(email, account)))
}

async fn faucet_account(
    State(state): State<AppState>,
    Json(payload): Json<FaucetRequest>,
) -> Result<Json<AccountResponse>, ApiError> {
    let email = payload.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let mut market = state.market.lock().expect("market mutex poisoned");
    let account = market.faucet_account(
        email,
        DEFAULT_INITIAL_USD_UNITS,
        state.initial_btc_sats,
    )?;

    Ok(Json(account_response(email, account)))
}

async fn deposit_account(
    State(state): State<AppState>,
    Json(payload): Json<FundsRequest>,
) -> Result<Json<AccountResponse>, ApiError> {
    let email = payload.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let usd_units = match payload.usd_units.as_deref() {
        Some(value) => parse_int_field(value, "usd_units")?,
        None => 0,
    };
    let btc_sats = match payload.btc_sats.as_deref() {
        Some(value) => parse_int_field(value, "btc_sats")?,
        None => 0,
    };

    let mut market = state.market.lock().expect("market mutex poisoned");
    let account = market.deposit(email, usd_units, btc_sats)?;

    Ok(Json(account_response(email, account)))
}

async fn withdraw_account(
    State(state): State<AppState>,
    Json(payload): Json<FundsRequest>,
) -> Result<Json<AccountResponse>, ApiError> {
    let email = payload.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let usd_units = match payload.usd_units.as_deref() {
        Some(value) => parse_int_field(value, "usd_units")?,
        None => 0,
    };
    let btc_sats = match payload.btc_sats.as_deref() {
        Some(value) => parse_int_field(value, "btc_sats")?,
        None => 0,
    };

    let mut market = state.market.lock().expect("market mutex poisoned");
    let account = market.withdraw(email, usd_units, btc_sats)?;

    Ok(Json(account_response(email, account)))
}

async fn get_orderbook(State(state): State<AppState>) -> Json<OrderBookResponse> {
    let market = state.market.lock().expect("market mutex poisoned");
    Json(orderbook_response(&market))
}

async fn list_orders(
    State(state): State<AppState>,
    Query(query): Query<AccountQuery>,
) -> Result<Json<Vec<OrderResponse>>, ApiError> {
    let email = query.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let market = state.market.lock().expect("market mutex poisoned");
    let orders = market
        .open_orders(email)
        .iter()
        .map(order_response)
        .collect();

    Ok(Json(orders))
}

async fn list_trades(State(state): State<AppState>) -> Json<Vec<TradeResponse>> {
    let market = state.market.lock().expect("market mutex poisoned");
    let trades = market
        .recent_trades(RECENT_TRADES_LIMIT)
        .iter()
        .map(trade_response)
        .collect();

    Json(trades)
}

async fn create_order(
    State(state): State<AppState>,
    Json(payload): Json<NewOrderRequest>,
) -> Result<(StatusCode, Json<PlaceOrderResponse>), ApiError> {
    let email = payload.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }
    if payload.order_type != "limit" {
        return Err(ApiError::bad_request("only limit orders are supported"));
    }

    let price_cents = parse_int_field(&payload.price_cents, "price_cents")?;
    let quantity_sats = parse_int_field(&payload.quantity_sats, "quantity_sats")?;
    let created_at = current_time_millis();

    let (response, event) = {
        let mut market = state.market.lock().expect("market mutex poisoned");
        let result = market.place_limit_order(
            email,
            payload.side,
            price_cents,
            quantity_sats,
            created_at,
        )?;
        let response = PlaceOrderResponse {
            order: order_response(&result.order),
            trades: result.trades.iter().map(trade_response).collect(),
        };
        let event = snapshot_market_event(&market);
        (response, event)
    };

    publish_market_event(&state, event);
    Ok((StatusCode::CREATED, Json(response)))
}

async fn cancel_order(
    State(state): State<AppState>,
    Path(order_id): Path<u64>,
    Query(query): Query<AccountQuery>,
) -> Result<Json<OrderResponse>, ApiError> {
    let email = query.email.trim();
    if email.is_empty() {
        return Err(ApiError::bad_request("email is required"));
    }

    let (order, event) = {
        let mut market = state.market.lock().expect("market mutex poisoned");
        let order = market.cancel_order(email, order_id)?;
        let event = snapshot_market_event(&market);
        (order, event)
    };

    publish_market_event(&state, event);
    Ok(Json(order_response(&order)))
}

async fn market_events(State(state): State<AppState>) -> impl IntoResponse {
    let rx = state.market_tx.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|result| match result {
        Ok(event) => {
            let sse_event = Event::default()
                .id(event.seq.to_string())
                .json_data(&event)
                .expect("market event should serialize to JSON");

            Some(Ok::<Event, Infallible>(sse_event))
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

fn app(state: AppState) -> Router {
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
        .route("/api/account", get(get_account))
        .route("/api/account/faucet", post(faucet_account))
        .route("/api/account/deposit", post(deposit_account))
        .route("/api/account/withdraw", post(withdraw_account))
        .route("/api/orderbook", get(get_orderbook))
        .route("/api/orders", get(list_orders))
        .route("/api/orders", post(create_order))
        .route("/api/orders/{id}", delete(cancel_order))
        .route("/api/trades", get(list_trades))
        .route("/api/market/events", get(market_events))
        .route_service("/", index)
        .nest_service("/assets", assets)
        .fallback_service(fallback)
        .with_state(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_money_fields_serialize_as_strings() {
        let account = Account {
            available_usd_units: 1_000_000_000_000_000,
            locked_usd_units: 25_000_000_000_000,
            available_btc_sats: 100_000_000,
            locked_btc_sats: 10_000_000,
        };
        let account_json = serde_json::to_value(account_response("a@example.com", &account)).unwrap();
        assert_eq!(account_json["available_usd_units"], "1000000000000000");
        assert_eq!(account_json["locked_usd_units"], "25000000000000");
        assert_eq!(account_json["available_btc_sats"], "100000000");
        assert_eq!(account_json["locked_btc_sats"], "10000000");

        let mut market = Market::new();
        market
            .ensure_account("a@example.com", DEFAULT_INITIAL_USD_UNITS, 1_000_000)
            .unwrap();
        let result = market
            .place_limit_order(
                "a@example.com",
                Side::Buy,
                10_000_000,
                500_000,
                123,
            )
            .unwrap();
        let order_json = serde_json::to_value(order_response(&result.order)).unwrap();
        assert_eq!(order_json["id"], result.order.id);
        assert_eq!(order_json["price_cents"], "10000000");
        assert_eq!(order_json["quantity_sats"], "500000");
        assert_eq!(order_json["remaining_sats"], "500000");

        let trade = Trade {
            id: 3,
            price_cents: 10_000_000,
            quantity_sats: 25_000_000,
            buyer_email: "a@example.com".to_string(),
            seller_email: "b@example.com".to_string(),
            buyer_order_id: 7,
            seller_order_id: 8,
            created_at: 123,
        };
        let trade_json = serde_json::to_value(trade_response(&trade)).unwrap();
        assert_eq!(trade_json["id"], 3);
        assert_eq!(trade_json["price_cents"], "10000000");
        assert_eq!(trade_json["quantity_sats"], "25000000");
    }

    #[test]
    fn integer_string_parsing_rejects_non_integers() {
        assert_eq!(parse_int_field(" 10000000 ", "price_cents").unwrap(), 10_000_000);
        assert_eq!(parse_int_field("-1", "price_cents").unwrap(), -1);
        assert!(parse_int_field("1.5", "price_cents").is_err());
        assert!(parse_int_field("abc", "price_cents").is_err());
        assert!(parse_int_field("", "price_cents").is_err());
    }

    #[test]
    fn decimal_usd_parsing_handles_rounding() {
        assert_eq!(parse_decimal_usd_to_cents("87123.45"), Some(8_712_345));
        assert_eq!(parse_decimal_usd_to_cents(" 87123.4 "), Some(8_712_340));
        assert_eq!(parse_decimal_usd_to_cents("87123"), Some(8_712_300));
        assert_eq!(parse_decimal_usd_to_cents("87123.456"), Some(8_712_346));
        assert_eq!(parse_decimal_usd_to_cents("0.999"), Some(100));
        assert_eq!(parse_decimal_usd_to_cents("-1"), None);
        assert_eq!(parse_decimal_usd_to_cents("abc"), None);
        assert_eq!(parse_decimal_usd_to_cents(""), None);
        assert_eq!(parse_decimal_usd_to_cents("1,000.00"), None);
    }

    #[test]
    fn seeded_market_uses_starting_price() {
        let market = seeded_market(8_712_300);
        assert_eq!(market.best_bid(), Some(8_702_300));
        assert_eq!(market.best_ask(), Some(8_722_300));

        let snapshot = market.order_book_snapshot(20);
        assert_eq!(snapshot.bids.len(), 8);
        assert_eq!(snapshot.asks.len(), 8);

        let base_level_size = seeded_level_quantity_sats(8_712_300);
        let (min_level_size, max_level_size) = seeded_quantity_bounds(base_level_size);
        assert!(min_level_size < max_level_size);
        assert!(
            snapshot
                .bids
                .iter()
                .chain(snapshot.asks.iter())
                .all(|level| {
                    level.quantity_sats >= min_level_size
                        && level.quantity_sats <= max_level_size
                })
        );
        assert!(snapshot
            .bids
            .iter()
            .chain(snapshot.asks.iter())
            .map(|level| level.quantity_sats)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            > 1);
    }

    #[test]
    fn seeded_level_sizes_scale_with_demo_grant() {
        assert_eq!(seeded_level_quantity_sats(10_000_000), 50_000);
        assert_eq!(seeded_level_quantity_sats(5_000_000), 100_000);
        assert_eq!(seeded_level_quantity_sats(4_000_000), 125_000);
        assert_eq!(jittered_level_quantity_sats(1), 1);

        let (min, max) = seeded_quantity_bounds(100_000);
        assert_eq!((min, max), (60_000, 140_000));
        for _ in 0..100 {
            let size = jittered_level_quantity_sats(100_000);
            assert!((min..=max).contains(&size));
        }
    }

    #[test]
    fn demo_grant_uses_equivalent_btc_at_starting_price() {
        assert_eq!(DEFAULT_INITIAL_USD_DOLLARS, 1_000);
        assert_eq!(initial_btc_sats_for_price(10_000_000), 1_000_000);
        assert_eq!(initial_btc_sats_for_price(5_000_000), 2_000_000);
        assert_eq!(btc_sats_for_usd_cents(100_000, 0), 0);
        assert_eq!(AppState::new(5_000_000).initial_btc_sats, 2_000_000);
    }

    #[test]
    fn status_payload_includes_git_sha_from_env() {
        assert_eq!(normalize_git_sha(None), "dev");
        assert_eq!(normalize_git_sha(Some("   ".to_string())), "dev");
        assert_eq!(normalize_git_sha(Some(" abc123 ".to_string())), "abc123");

        let payload = status_payload(&AppState::new(5_000_000).git_sha);
        assert_eq!(payload["status"], "ok");
        assert!(payload["git_sha"].as_str().is_some_and(|sha| !sha.is_empty()));
    }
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

    let (starting_price_cents, price_source) = resolve_starting_price_cents().await;
    println!(
        "Starting BTC price: ${}.{:02} (source: {price_source})",
        starting_price_cents / 100,
        starting_price_cents % 100
    );
    let initial_btc_sats = initial_btc_sats_for_price(starting_price_cents);
    println!(
        "Default demo grant: ${}.{:02} and {}",
        DEFAULT_INITIAL_USD_DOLLARS,
        0,
        format_btc_sats(initial_btc_sats)
    );
    let state = AppState::new(starting_price_cents);
    println!("Git SHA: {}", state.git_sha);
    println!("Listening on http://{addr}");
    println!("UI: http://{addr}/");
    axum::serve(listener, app(state))
        .await
        .expect("server error");
}
