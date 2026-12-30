use super::*;

const PRICE_99K: i64 = 9_900_000;
const PRICE_100K: i64 = 10_000_000;
const PRICE_101K: i64 = 10_100_000;
const PRICE_102K: i64 = 10_200_000;
const ONE_BTC: i64 = SATS_PER_BTC;
const HALF_BTC: i64 = SATS_PER_BTC / 2;
const QUARTER_BTC: i64 = SATS_PER_BTC / 4;

fn usd(amount: i64) -> i64 {
    amount * USD_UNITS_PER_USD
}

fn total_usd(market: &Market) -> i64 {
    market
        .accounts
        .values()
        .map(|account| account.available_usd_units + account.locked_usd_units)
        .sum()
}

fn total_btc(market: &Market) -> i64 {
    market
        .accounts
        .values()
        .map(|account| account.available_btc_sats + account.locked_btc_sats)
        .sum()
}

#[test]
fn ensure_account_is_idempotent_and_rejects_invalid_inputs() {
    let mut market = Market::new();

    market.ensure_account(" alice ", usd(100), ONE_BTC).unwrap();
    market.ensure_account("alice", usd(999), 999).unwrap();

    let account = market.account("alice").unwrap();
    assert_eq!(account.available_usd_units, usd(100));
    assert_eq!(account.available_btc_sats, ONE_BTC);
    assert_eq!(account.locked_usd_units, 0);
    assert_eq!(account.locked_btc_sats, 0);

    assert_eq!(
        market.ensure_account("   ", 0, 0).unwrap_err(),
        MarketError::InvalidEmail
    );
    assert_eq!(
        market.ensure_account("bob", -1, 0).unwrap_err(),
        MarketError::InvalidAmount
    );
    assert_eq!(
        market.ensure_account("bob", 0, -1).unwrap_err(),
        MarketError::InvalidAmount
    );
}

#[test]
fn resting_limit_buy_locks_usd() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(100_000), ONE_BTC).unwrap();

    let result = market
        .place_limit_order("alice", Side::Buy, PRICE_100K, HALF_BTC, 10)
        .unwrap();

    assert!(result.trades.is_empty());
    assert_eq!(result.order.status, OrderStatus::Open);
    assert_eq!(result.order.remaining_sats, HALF_BTC);
    assert_eq!(market.best_bid(), Some(PRICE_100K));
    assert_eq!(market.best_ask(), None);

    let account = market.account("alice").unwrap();
    assert_eq!(account.available_usd_units, usd(50_000));
    assert_eq!(account.locked_usd_units, usd(50_000));
    assert_eq!(account.available_btc_sats, ONE_BTC);
    assert_eq!(account.locked_btc_sats, 0);
    assert_eq!(total_usd(&market), usd(100_000));
    assert_eq!(total_btc(&market), ONE_BTC);
}

#[test]
fn resting_limit_sell_locks_btc() {
    let mut market = Market::new();
    market.ensure_account("alice", 0, ONE_BTC).unwrap();

    let result = market
        .place_limit_order("alice", Side::Sell, PRICE_100K, HALF_BTC, 10)
        .unwrap();

    assert!(result.trades.is_empty());
    assert_eq!(result.order.status, OrderStatus::Open);
    assert_eq!(market.best_bid(), None);
    assert_eq!(market.best_ask(), Some(PRICE_100K));

    let account = market.account("alice").unwrap();
    assert_eq!(account.available_usd_units, 0);
    assert_eq!(account.locked_usd_units, 0);
    assert_eq!(account.available_btc_sats, HALF_BTC);
    assert_eq!(account.locked_btc_sats, HALF_BTC);
}

#[test]
fn crossing_buy_fills_at_resting_price_and_releases_leftover_reserve() {
    let mut market = Market::new();
    market.ensure_account("alice", 0, ONE_BTC).unwrap();
    market.ensure_account("bob", usd(100_000), 0).unwrap();

    let sell = market
        .place_limit_order("alice", Side::Sell, PRICE_100K, HALF_BTC, 10)
        .unwrap();
    let buy = market
        .place_limit_order("bob", Side::Buy, PRICE_101K, HALF_BTC, 20)
        .unwrap();

    assert_eq!(buy.order.status, OrderStatus::Filled);
    assert_eq!(buy.trades.len(), 1);

    let trade = &buy.trades[0];
    assert_eq!(trade.id, 1);
    assert_eq!(trade.price_cents, PRICE_100K);
    assert_eq!(trade.quantity_sats, HALF_BTC);
    assert_eq!(trade.buyer_email, "bob");
    assert_eq!(trade.seller_email, "alice");
    assert_eq!(trade.buyer_order_id, buy.order.id);
    assert_eq!(trade.seller_order_id, sell.order.id);
    assert_eq!(trade.created_at, 20);

    assert_eq!(market.best_bid(), None);
    assert_eq!(market.best_ask(), None);
    assert_eq!(market.trades().len(), 1);
    assert!(market.open_orders("alice").is_empty());
    assert!(market.open_orders("bob").is_empty());

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_btc_sats, HALF_BTC);
    assert_eq!(alice.locked_btc_sats, 0);
    assert_eq!(alice.available_usd_units, usd(50_000));
    assert_eq!(alice.locked_usd_units, 0);

    let bob = market.account("bob").unwrap();
    assert_eq!(bob.available_btc_sats, HALF_BTC);
    assert_eq!(bob.locked_btc_sats, 0);
    assert_eq!(bob.available_usd_units, usd(50_000));
    assert_eq!(bob.locked_usd_units, 0);

    assert_eq!(total_usd(&market), usd(100_000));
    assert_eq!(total_btc(&market), ONE_BTC);
}

#[test]
fn partial_fill_leaves_remainder_and_cancel_releases_locked_btc() {
    let mut market = Market::new();
    market.ensure_account("alice", 0, ONE_BTC).unwrap();
    market.ensure_account("bob", usd(100_000), 0).unwrap();

    let sell = market
        .place_limit_order("alice", Side::Sell, PRICE_100K, ONE_BTC, 10)
        .unwrap();
    let buy = market
        .place_limit_order("bob", Side::Buy, PRICE_100K, 40_000_000, 20)
        .unwrap();

    assert_eq!(buy.order.status, OrderStatus::Filled);
    assert_eq!(buy.trades.len(), 1);
    assert_eq!(buy.trades[0].quantity_sats, 40_000_000);

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(40_000));
    assert_eq!(alice.available_btc_sats, 0);
    assert_eq!(alice.locked_btc_sats, 60_000_000);

    assert_eq!(market.best_ask(), Some(PRICE_100K));
    let open = market.open_orders("alice");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, sell.order.id);
    assert_eq!(open[0].status, OrderStatus::PartiallyFilled);
    assert_eq!(open[0].remaining_sats, 60_000_000);

    assert_eq!(
        market.cancel_order("bob", sell.order.id).unwrap_err(),
        MarketError::OrderNotFound(sell.order.id)
    );

    let cancelled = market.cancel_order("alice", sell.order.id).unwrap();
    assert_eq!(cancelled.status, OrderStatus::Cancelled);
    assert_eq!(cancelled.remaining_sats, 60_000_000);
    assert_eq!(market.best_ask(), None);
    assert!(market.open_orders("alice").is_empty());

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.locked_btc_sats, 0);
    assert_eq!(alice.available_btc_sats, 60_000_000);

    assert_eq!(
        market.cancel_order("alice", sell.order.id).unwrap_err(),
        MarketError::OrderNotFound(sell.order.id)
    );

    assert_eq!(total_usd(&market), usd(100_000));
    assert_eq!(total_btc(&market), ONE_BTC);
}

#[test]
fn partially_filled_buy_rests_remaining_and_cancel_releases_reserved_usd() {
    let mut market = Market::new();
    market.ensure_account("alice", 0, ONE_BTC).unwrap();
    market.ensure_account("bob", usd(100_000), 0).unwrap();

    market
        .place_limit_order("alice", Side::Sell, PRICE_100K, 30_000_000, 10)
        .unwrap();
    let buy = market
        .place_limit_order("bob", Side::Buy, PRICE_100K, HALF_BTC, 20)
        .unwrap();

    assert_eq!(buy.trades.len(), 1);
    assert_eq!(buy.trades[0].quantity_sats, 30_000_000);
    assert_eq!(buy.order.status, OrderStatus::PartiallyFilled);
    assert_eq!(buy.order.remaining_sats, 20_000_000);
    assert_eq!(market.best_ask(), None);
    assert_eq!(market.best_bid(), Some(PRICE_100K));

    let bob = market.account("bob").unwrap();
    assert_eq!(bob.available_btc_sats, 30_000_000);
    assert_eq!(bob.available_usd_units, usd(50_000));
    assert_eq!(bob.locked_usd_units, usd(20_000));

    let open = market.open_orders("bob");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, buy.order.id);
    assert_eq!(open[0].remaining_sats, 20_000_000);

    let cancelled = market.cancel_order("bob", buy.order.id).unwrap();
    assert_eq!(cancelled.status, OrderStatus::Cancelled);
    assert_eq!(cancelled.remaining_sats, 20_000_000);
    assert_eq!(market.best_bid(), None);

    let bob = market.account("bob").unwrap();
    assert_eq!(bob.available_usd_units, usd(70_000));
    assert_eq!(bob.locked_usd_units, 0);
    assert_eq!(bob.available_btc_sats, 30_000_000);
    assert_eq!(total_usd(&market), usd(100_000));
    assert_eq!(total_btc(&market), ONE_BTC);
}

#[test]
fn asks_match_in_price_then_time_order() {
    let mut market = Market::new();
    market.ensure_account("alice", 0, ONE_BTC).unwrap();
    market.ensure_account("bob", 0, ONE_BTC).unwrap();
    market.ensure_account("carol", 0, ONE_BTC).unwrap();
    market.ensure_account("dave", usd(200_000), 0).unwrap();

    let sell_alice = market
        .place_limit_order("alice", Side::Sell, PRICE_101K, HALF_BTC, 1)
        .unwrap();
    market
        .place_limit_order("bob", Side::Sell, PRICE_100K, HALF_BTC, 2)
        .unwrap();
    market
        .place_limit_order("carol", Side::Sell, PRICE_100K, HALF_BTC, 3)
        .unwrap();

    let buy = market
        .place_limit_order("dave", Side::Buy, PRICE_101K, 75_000_000, 4)
        .unwrap();

    assert_eq!(buy.order.status, OrderStatus::Filled);
    assert_eq!(buy.trades.len(), 2);

    assert_eq!(buy.trades[0].seller_email, "bob");
    assert_eq!(buy.trades[0].price_cents, PRICE_100K);
    assert_eq!(buy.trades[0].quantity_sats, HALF_BTC);

    assert_eq!(buy.trades[1].seller_email, "carol");
    assert_eq!(buy.trades[1].price_cents, PRICE_100K);
    assert_eq!(buy.trades[1].quantity_sats, 25_000_000);

    assert_eq!(market.best_ask(), Some(PRICE_100K));

    let open_alice = market.open_orders("alice");
    assert_eq!(open_alice.len(), 1);
    assert_eq!(open_alice[0].id, sell_alice.order.id);
    assert_eq!(open_alice[0].remaining_sats, HALF_BTC);

    let open_carol = market.open_orders("carol");
    assert_eq!(open_carol.len(), 1);
    assert_eq!(open_carol[0].status, OrderStatus::PartiallyFilled);
    assert_eq!(open_carol[0].remaining_sats, 25_000_000);

    assert!(market.open_orders("bob").is_empty());

    let dave = market.account("dave").unwrap();
    assert_eq!(dave.available_btc_sats, 75_000_000);
    assert_eq!(dave.available_usd_units, usd(125_000));
    assert_eq!(dave.locked_usd_units, 0);

    assert_eq!(total_usd(&market), usd(200_000));
    assert_eq!(total_btc(&market), 3 * ONE_BTC);
}

#[test]
fn bids_match_in_price_then_time_order() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(200_000), 0).unwrap();
    market.ensure_account("bob", usd(200_000), 0).unwrap();
    market.ensure_account("carol", usd(200_000), 0).unwrap();
    market.ensure_account("dave", 0, ONE_BTC).unwrap();

    market
        .place_limit_order("alice", Side::Buy, PRICE_99K, HALF_BTC, 1)
        .unwrap();
    market
        .place_limit_order("bob", Side::Buy, PRICE_100K, HALF_BTC, 2)
        .unwrap();
    market
        .place_limit_order("carol", Side::Buy, PRICE_100K, HALF_BTC, 3)
        .unwrap();

    let sell = market
        .place_limit_order("dave", Side::Sell, PRICE_99K, 75_000_000, 4)
        .unwrap();

    assert_eq!(sell.order.status, OrderStatus::Filled);
    assert_eq!(sell.trades.len(), 2);

    assert_eq!(sell.trades[0].buyer_email, "bob");
    assert_eq!(sell.trades[0].price_cents, PRICE_100K);
    assert_eq!(sell.trades[0].quantity_sats, HALF_BTC);

    assert_eq!(sell.trades[1].buyer_email, "carol");
    assert_eq!(sell.trades[1].price_cents, PRICE_100K);
    assert_eq!(sell.trades[1].quantity_sats, 25_000_000);

    assert_eq!(market.best_bid(), Some(PRICE_100K));

    let open_alice = market.open_orders("alice");
    assert_eq!(open_alice.len(), 1);
    assert_eq!(open_alice[0].status, OrderStatus::Open);
    assert_eq!(open_alice[0].remaining_sats, HALF_BTC);

    let open_carol = market.open_orders("carol");
    assert_eq!(open_carol.len(), 1);
    assert_eq!(open_carol[0].status, OrderStatus::PartiallyFilled);
    assert_eq!(open_carol[0].remaining_sats, 25_000_000);

    assert!(market.open_orders("bob").is_empty());

    let carol = market.account("carol").unwrap();
    assert_eq!(carol.available_usd_units, usd(150_000));
    assert_eq!(carol.locked_usd_units, usd(25_000));

    let dave = market.account("dave").unwrap();
    assert_eq!(dave.available_usd_units, usd(75_000));
    assert_eq!(dave.available_btc_sats, 25_000_000);
    assert_eq!(dave.locked_btc_sats, 0);

    assert_eq!(total_usd(&market), usd(600_000));
    assert_eq!(total_btc(&market), ONE_BTC);
}

#[test]
fn insufficient_balances_are_rejected_without_state_changes() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(1_000), 0).unwrap();

    let error = market
        .place_limit_order("alice", Side::Buy, PRICE_100K, 2_000_000, 1)
        .unwrap_err();
    assert_eq!(
        error,
        MarketError::InsufficientUsd {
            required: usd(2_000),
            available: usd(1_000),
        }
    );

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(1_000));
    assert_eq!(alice.locked_usd_units, 0);
    assert_eq!(alice.available_btc_sats, 0);
    assert_eq!(market.best_bid(), None);
    assert!(market.trades().is_empty());

    let error = market
        .place_limit_order("alice", Side::Sell, PRICE_100K, 1, 2)
        .unwrap_err();
    assert_eq!(
        error,
        MarketError::InsufficientBtc {
            required: 1,
            available: 0,
        }
    );

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(1_000));
    assert_eq!(alice.locked_usd_units, 0);
    assert_eq!(alice.available_btc_sats, 0);
    assert_eq!(alice.locked_btc_sats, 0);
    assert_eq!(market.best_ask(), None);
}

#[test]
fn invalid_orders_and_overflow_are_rejected_without_state_changes() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(1_000), ONE_BTC).unwrap();

    assert_eq!(
        market
            .place_limit_order("alice", Side::Buy, 0, 1, 1)
            .unwrap_err(),
        MarketError::InvalidPrice
    );
    assert_eq!(
        market
            .place_limit_order("alice", Side::Buy, -1, 1, 1)
            .unwrap_err(),
        MarketError::InvalidPrice
    );
    assert_eq!(
        market
            .place_limit_order("alice", Side::Buy, 1, 0, 1)
            .unwrap_err(),
        MarketError::InvalidQuantity
    );
    assert_eq!(
        market
            .place_limit_order("alice", Side::Sell, 1, -1, 1)
            .unwrap_err(),
        MarketError::InvalidQuantity
    );
    assert_eq!(
        market
            .place_limit_order("bob", Side::Buy, 1, 1, 1)
            .unwrap_err(),
        MarketError::AccountNotFound("bob".to_string())
    );
    assert_eq!(
        market
            .place_limit_order("alice", Side::Sell, i64::MAX, 2, 1)
            .unwrap_err(),
        MarketError::AmountOverflow
    );

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(1_000));
    assert_eq!(alice.locked_usd_units, 0);
    assert_eq!(alice.available_btc_sats, ONE_BTC);
    assert_eq!(alice.locked_btc_sats, 0);
    assert_eq!(market.best_bid(), None);
    assert_eq!(market.best_ask(), None);
    assert!(market.trades().is_empty());
}

#[test]
fn self_trade_buy_against_own_ask_is_rejected() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(200_000), 2 * ONE_BTC).unwrap();

    let sell = market
        .place_limit_order("alice", Side::Sell, PRICE_100K, HALF_BTC, 1)
        .unwrap();

    let error = market
        .place_limit_order("alice", Side::Buy, PRICE_100K, QUARTER_BTC, 2)
        .unwrap_err();
    assert_eq!(error, MarketError::SelfTrade);

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(200_000));
    assert_eq!(alice.locked_usd_units, 0);
    assert_eq!(alice.available_btc_sats, 2 * ONE_BTC - HALF_BTC);
    assert_eq!(alice.locked_btc_sats, HALF_BTC);

    assert_eq!(market.best_bid(), None);
    assert_eq!(market.best_ask(), Some(PRICE_100K));
    assert!(market.trades().is_empty());

    let open = market.open_orders("alice");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, sell.order.id);
    assert_eq!(open[0].status, OrderStatus::Open);
}

#[test]
fn self_trade_sell_against_own_bid_is_rejected() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(200_000), 2 * ONE_BTC).unwrap();

    let buy = market
        .place_limit_order("alice", Side::Buy, PRICE_100K, HALF_BTC, 1)
        .unwrap();

    let error = market
        .place_limit_order("alice", Side::Sell, PRICE_99K, QUARTER_BTC, 2)
        .unwrap_err();
    assert_eq!(error, MarketError::SelfTrade);

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(150_000));
    assert_eq!(alice.locked_usd_units, usd(50_000));
    assert_eq!(alice.available_btc_sats, 2 * ONE_BTC);
    assert_eq!(alice.locked_btc_sats, 0);

    assert_eq!(market.best_bid(), Some(PRICE_100K));
    assert_eq!(market.best_ask(), None);
    assert!(market.trades().is_empty());

    let open = market.open_orders("alice");
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].id, buy.order.id);
    assert_eq!(open[0].status, OrderStatus::Open);
}

#[test]
fn non_crossing_orders_from_the_same_account_are_allowed() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(200_000), 2 * ONE_BTC).unwrap();

    let sell = market
        .place_limit_order("alice", Side::Sell, PRICE_101K, HALF_BTC, 1)
        .unwrap();
    let buy = market
        .place_limit_order("alice", Side::Buy, PRICE_100K, QUARTER_BTC, 2)
        .unwrap();

    assert!(buy.trades.is_empty());
    assert_eq!(sell.order.status, OrderStatus::Open);
    assert_eq!(buy.order.status, OrderStatus::Open);
    assert_eq!(market.best_bid(), Some(PRICE_100K));
    assert_eq!(market.best_ask(), Some(PRICE_101K));
    assert!(market.trades().is_empty());

    let open = market.open_orders("alice");
    assert_eq!(open.len(), 2);
    assert!(open.iter().any(|order| order.id == sell.order.id));
    assert!(open.iter().any(|order| order.id == buy.order.id));

    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(175_000));
    assert_eq!(alice.locked_usd_units, usd(25_000));
    assert_eq!(alice.available_btc_sats, 2 * ONE_BTC - HALF_BTC);
    assert_eq!(alice.locked_btc_sats, HALF_BTC);
}

#[test]
fn order_book_snapshot_aggregates_levels_and_orders_best_first() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(200_000), 2 * ONE_BTC).unwrap();
    market.ensure_account("bob", usd(200_000), 2 * ONE_BTC).unwrap();
    market.ensure_account("carol", 0, 2 * ONE_BTC).unwrap();

    market
        .place_limit_order("alice", Side::Buy, PRICE_99K, HALF_BTC, 1)
        .unwrap();
    market
        .place_limit_order("bob", Side::Buy, PRICE_100K, QUARTER_BTC, 2)
        .unwrap();
    market
        .place_limit_order("alice", Side::Buy, PRICE_100K, QUARTER_BTC, 3)
        .unwrap();
    market
        .place_limit_order("carol", Side::Sell, PRICE_101K, HALF_BTC, 4)
        .unwrap();
    market
        .place_limit_order("carol", Side::Sell, PRICE_102K, QUARTER_BTC, 5)
        .unwrap();
    market
        .place_limit_order("carol", Side::Sell, PRICE_102K, QUARTER_BTC, 6)
        .unwrap();

    let snapshot = market.order_book_snapshot(10);
    assert_eq!(
        snapshot.bids,
        vec![
            BookLevel {
                price_cents: PRICE_100K,
                quantity_sats: HALF_BTC,
            },
            BookLevel {
                price_cents: PRICE_99K,
                quantity_sats: HALF_BTC,
            },
        ]
    );
    assert_eq!(
        snapshot.asks,
        vec![
            BookLevel {
                price_cents: PRICE_101K,
                quantity_sats: HALF_BTC,
            },
            BookLevel {
                price_cents: PRICE_102K,
                quantity_sats: HALF_BTC,
            },
        ]
    );

    let shallow = market.order_book_snapshot(1);
    assert_eq!(shallow.bids.len(), 1);
    assert_eq!(shallow.bids[0].price_cents, PRICE_100K);
    assert_eq!(shallow.asks.len(), 1);
    assert_eq!(shallow.asks[0].price_cents, PRICE_101K);
    assert_eq!(market.last_price_cents(), None);

    let sell = market
        .place_limit_order("carol", Side::Sell, PRICE_100K, QUARTER_BTC, 7)
        .unwrap();
    assert_eq!(market.last_price_cents(), Some(PRICE_100K));
    assert_eq!(market.recent_trades(1).len(), 1);
    assert_eq!(market.recent_trades(1)[0].id, sell.trades[0].id);
}

#[test]
fn faucet_resets_balance_but_requires_no_open_orders() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(10), 100).unwrap();

    let demo_btc_sats = 10_000_000;
    let account = market
        .faucet_account("alice", DEFAULT_INITIAL_USD_UNITS, demo_btc_sats)
        .unwrap();
    assert_eq!(account.available_usd_units, DEFAULT_INITIAL_USD_UNITS);
    assert_eq!(account.available_btc_sats, demo_btc_sats);
    assert_eq!(account.locked_usd_units, 0);
    assert_eq!(account.locked_btc_sats, 0);

    market
        .place_limit_order("alice", Side::Buy, PRICE_100K, 100_000, 1)
        .unwrap();
    assert_eq!(
        market
            .faucet_account("alice", DEFAULT_INITIAL_USD_UNITS, demo_btc_sats)
            .unwrap_err(),
        MarketError::HasOpenOrders
    );

    assert_eq!(
        market
            .faucet_account("   ", DEFAULT_INITIAL_USD_UNITS, demo_btc_sats)
            .unwrap_err(),
        MarketError::InvalidEmail
    );
    assert_eq!(
        market
            .faucet_account("bob", -1, demo_btc_sats)
            .unwrap_err(),
        MarketError::InvalidAmount
    );
    assert_eq!(
        market
            .faucet_account("bob", DEFAULT_INITIAL_USD_UNITS, -1)
            .unwrap_err(),
        MarketError::InvalidAmount
    );
}

#[test]
fn deposit_adds_available_balances_even_with_open_orders() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(100), 100).unwrap();
    market
        .place_limit_order("alice", Side::Buy, PRICE_100K, 100_000, 1)
        .unwrap();

    let account = market
        .deposit("alice", usd(1_000), 1_000_000)
        .unwrap();
    assert_eq!(account.available_usd_units, usd(1_000));
    assert_eq!(account.locked_usd_units, usd(100));
    assert_eq!(account.available_btc_sats, 1_000_100);
    assert_eq!(account.locked_btc_sats, 0);

    let account = market.deposit("alice", usd(25), 50).unwrap();
    assert_eq!(account.available_usd_units, usd(1_025));
    assert_eq!(account.available_btc_sats, 1_000_150);

    let bob = market.deposit(" bob ", usd(5), 42).unwrap();
    assert_eq!(bob.available_usd_units, usd(5));
    assert_eq!(bob.available_btc_sats, 42);
    assert_eq!(bob.locked_usd_units, 0);
    assert_eq!(bob.locked_btc_sats, 0);

    assert_eq!(
        market.deposit("   ", 1, 0).unwrap_err(),
        MarketError::InvalidEmail
    );
    assert_eq!(
        market.deposit("alice", -1, 0).unwrap_err(),
        MarketError::InvalidDepositAmount
    );
    assert_eq!(
        market.deposit("alice", 0, -1).unwrap_err(),
        MarketError::InvalidDepositAmount
    );
    assert_eq!(
        market.deposit("alice", 0, 0).unwrap_err(),
        MarketError::InvalidDepositAmount
    );
}

#[test]
fn deposit_overflow_is_atomic() {
    let mut market = Market::new();
    market.ensure_account("alice", i64::MAX, 100).unwrap();

    assert_eq!(
        market.deposit("alice", 1, 50).unwrap_err(),
        MarketError::AmountOverflow
    );
    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, i64::MAX);
    assert_eq!(alice.available_btc_sats, 100);

    market.ensure_account("bob", 0, i64::MAX).unwrap();
    assert_eq!(
        market.deposit("bob", 50, 1).unwrap_err(),
        MarketError::AmountOverflow
    );
    let bob = market.account("bob").unwrap();
    assert_eq!(bob.available_usd_units, 0);
    assert_eq!(bob.available_btc_sats, i64::MAX);
}

#[test]
fn withdraw_removes_available_balances_and_respects_locks() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(2_000), 300).unwrap();
    market
        .place_limit_order("alice", Side::Buy, PRICE_100K, 100_000, 1)
        .unwrap();

    let account = market.withdraw("alice", usd(1_000), 100).unwrap();
    assert_eq!(account.available_usd_units, usd(900));
    assert_eq!(account.locked_usd_units, usd(100));
    assert_eq!(account.available_btc_sats, 200);
    assert_eq!(account.locked_btc_sats, 0);

    assert_eq!(
        market.withdraw("alice", usd(901), 0).unwrap_err(),
        MarketError::InsufficientUsd {
            required: usd(901),
            available: usd(900),
        }
    );
    assert_eq!(
        market.withdraw("alice", 0, 201).unwrap_err(),
        MarketError::InsufficientBtc {
            required: 201,
            available: 200,
        }
    );

    let account = market.withdraw("alice", usd(900), 200).unwrap();
    assert_eq!(account.available_usd_units, 0);
    assert_eq!(account.available_btc_sats, 0);
    assert_eq!(account.locked_usd_units, usd(100));

    assert_eq!(
        market.withdraw("missing", 1, 0).unwrap_err(),
        MarketError::AccountNotFound("missing".to_string())
    );
    assert_eq!(
        market.withdraw("   ", 1, 0).unwrap_err(),
        MarketError::InvalidEmail
    );
    assert_eq!(
        market.withdraw("alice", -1, 0).unwrap_err(),
        MarketError::InvalidWithdrawAmount
    );
    assert_eq!(
        market.withdraw("alice", 0, 0).unwrap_err(),
        MarketError::InvalidWithdrawAmount
    );
}

#[test]
fn withdraw_is_atomic_when_one_asset_is_insufficient() {
    let mut market = Market::new();
    market.ensure_account("alice", usd(1_000), 100).unwrap();

    assert_eq!(
        market.withdraw("alice", usd(500), 101).unwrap_err(),
        MarketError::InsufficientBtc {
            required: 101,
            available: 100,
        }
    );
    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(1_000));
    assert_eq!(alice.available_btc_sats, 100);

    assert_eq!(
        market.withdraw("alice", usd(1_001), 50).unwrap_err(),
        MarketError::InsufficientUsd {
            required: usd(1_001),
            available: usd(1_000),
        }
    );
    let alice = market.account("alice").unwrap();
    assert_eq!(alice.available_usd_units, usd(1_000));
    assert_eq!(alice.available_btc_sats, 100);
}
