use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap, VecDeque},
    fmt,
};

use serde::{Deserialize, Serialize};

/// One BTC is 100,000,000 satoshis.
pub const SATS_PER_BTC: i64 = 100_000_000;

/// USD balances are stored in units of 1e-10 USD, making
/// `price_cents * quantity_sats` exact:
/// (1e-2 USD / BTC) * (1e-8 BTC) = 1e-10 USD.
pub const USD_UNITS_PER_USD: i64 = 10_000_000_000;

pub const DEFAULT_INITIAL_USD_DOLLARS: i64 = 1_000;
pub const DEFAULT_INITIAL_USD_UNITS: i64 = DEFAULT_INITIAL_USD_DOLLARS * USD_UNITS_PER_USD;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Buy,
    Sell,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrderStatus {
    Open,
    PartiallyFilled,
    Filled,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Account {
    pub available_usd_units: i64,
    pub available_btc_sats: i64,
    pub locked_usd_units: i64,
    pub locked_btc_sats: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Order {
    pub id: u64,
    pub email: String,
    pub side: Side,
    pub price_cents: i64,
    pub quantity_sats: i64,
    pub remaining_sats: i64,
    pub status: OrderStatus,
    pub created_at: u64,
    #[serde(skip)]
    reserved_usd_units: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Trade {
    pub id: u64,
    pub price_cents: i64,
    pub quantity_sats: i64,
    pub buyer_email: String,
    pub seller_email: String,
    pub buyer_order_id: u64,
    pub seller_order_id: u64,
    pub created_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BookLevel {
    pub price_cents: i64,
    pub quantity_sats: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OrderBookSnapshot {
    pub bids: Vec<BookLevel>,
    pub asks: Vec<BookLevel>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaceOrderResult {
    pub order: Order,
    pub trades: Vec<Trade>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarketError {
    InvalidEmail,
    InvalidAmount,
    InvalidPrice,
    InvalidQuantity,
    AccountNotFound(String),
    InsufficientUsd { required: i64, available: i64 },
    InsufficientBtc { required: i64, available: i64 },
    OrderNotFound(u64),
    HasOpenOrders,
    SelfTrade,
    AmountOverflow,
    InvalidDepositAmount,
    InvalidWithdrawAmount,
}

impl fmt::Display for MarketError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEmail => write!(f, "email is required"),
            Self::InvalidAmount => write!(f, "initial balances cannot be negative"),
            Self::InvalidPrice => write!(f, "price must be positive"),
            Self::InvalidQuantity => write!(f, "quantity must be positive"),
            Self::AccountNotFound(email) => write!(f, "account not found: {email}"),
            Self::InsufficientUsd { required, available } => {
                write!(f, "insufficient USD: need {required}, have {available}")
            }
            Self::InsufficientBtc { required, available } => {
                write!(f, "insufficient BTC: need {required}, have {available}")
            }
            Self::OrderNotFound(id) => write!(f, "open order not found: {id}"),
            Self::HasOpenOrders => write!(f, "cancel open orders before resetting balances"),
            Self::SelfTrade => write!(f, "order would cross your own resting order"),
            Self::AmountOverflow => write!(f, "order notional is too large"),
            Self::InvalidDepositAmount => write!(f, "deposit amount must be greater than zero"),
            Self::InvalidWithdrawAmount => write!(f, "withdrawal amount must be greater than zero"),
        }
    }
}

impl std::error::Error for MarketError {}

#[derive(Debug)]
pub struct Market {
    accounts: HashMap<String, Account>,
    bids: BTreeMap<Reverse<i64>, VecDeque<Order>>,
    asks: BTreeMap<i64, VecDeque<Order>>,
    order_index: HashMap<u64, (Side, i64)>,
    trades: Vec<Trade>,
    next_order_id: u64,
    next_trade_id: u64,
}

impl Default for Market {
    fn default() -> Self {
        Self::new()
    }
}

impl Market {
    pub fn new() -> Self {
        Self {
            accounts: HashMap::new(),
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            order_index: HashMap::new(),
            trades: Vec::new(),
            next_order_id: 1,
            next_trade_id: 1,
        }
    }

    /// Creates an account with the given balances if it does not already exist.
    /// Existing accounts are left unchanged.
    pub fn ensure_account(
        &mut self,
        email: &str,
        usd_units: i64,
        btc_sats: i64,
    ) -> Result<&Account, MarketError> {
        let email = email.trim();

        if email.is_empty() {
            return Err(MarketError::InvalidEmail);
        }
        if usd_units < 0 || btc_sats < 0 {
            return Err(MarketError::InvalidAmount);
        }

        Ok(self.accounts.entry(email.to_string()).or_insert(Account {
            available_usd_units: usd_units,
            available_btc_sats: btc_sats,
            locked_usd_units: 0,
            locked_btc_sats: 0,
        }))
    }

    pub fn account(&self, email: &str) -> Option<&Account> {
        self.accounts.get(email.trim())
    }

    /// Resets an account to the given demo balances. Fails if the account
    /// still has resting orders, because resetting would discard locked funds.
    pub fn faucet_account(
        &mut self,
        email: &str,
        usd_units: i64,
        btc_sats: i64,
    ) -> Result<&Account, MarketError> {
        let email = email.trim();

        if email.is_empty() {
            return Err(MarketError::InvalidEmail);
        }
        if usd_units < 0 || btc_sats < 0 {
            return Err(MarketError::InvalidAmount);
        }
        if !self.open_orders(email).is_empty() {
            return Err(MarketError::HasOpenOrders);
        }

        let account = self
            .accounts
            .entry(email.to_string())
            .or_insert(Account {
                available_usd_units: 0,
                available_btc_sats: 0,
                locked_usd_units: 0,
                locked_btc_sats: 0,
            });

        account.available_usd_units = usd_units;
        account.available_btc_sats = btc_sats;
        account.locked_usd_units = 0;
        account.locked_btc_sats = 0;

        Ok(account)
    }

    /// Adds paper funds to an account's available balances. Creates the
    /// account if it does not exist. Existing locked balances are untouched.
    pub fn deposit(
        &mut self,
        email: &str,
        usd_units: i64,
        btc_sats: i64,
    ) -> Result<&Account, MarketError> {
        let email = email.trim();

        if email.is_empty() {
            return Err(MarketError::InvalidEmail);
        }
        if usd_units < 0 || btc_sats < 0 || (usd_units == 0 && btc_sats == 0) {
            return Err(MarketError::InvalidDepositAmount);
        }

        let account = self
            .accounts
            .entry(email.to_string())
            .or_insert(Account {
                available_usd_units: 0,
                available_btc_sats: 0,
                locked_usd_units: 0,
                locked_btc_sats: 0,
            });

        let next_usd = account
            .available_usd_units
            .checked_add(usd_units)
            .ok_or(MarketError::AmountOverflow)?;
        let next_btc = account
            .available_btc_sats
            .checked_add(btc_sats)
            .ok_or(MarketError::AmountOverflow)?;

        account.available_usd_units = next_usd;
        account.available_btc_sats = next_btc;

        Ok(account)
    }

    /// Removes paper funds from an account's available balances. Locked
    /// balances are untouched, and the withdrawal fails atomically if either
    /// requested asset is insufficient.
    pub fn withdraw(
        &mut self,
        email: &str,
        usd_units: i64,
        btc_sats: i64,
    ) -> Result<&Account, MarketError> {
        let email = email.trim();

        if email.is_empty() {
            return Err(MarketError::InvalidEmail);
        }
        if usd_units < 0 || btc_sats < 0 || (usd_units == 0 && btc_sats == 0) {
            return Err(MarketError::InvalidWithdrawAmount);
        }

        let account = self
            .accounts
            .get_mut(email)
            .ok_or_else(|| MarketError::AccountNotFound(email.to_string()))?;

        if account.available_usd_units < usd_units {
            return Err(MarketError::InsufficientUsd {
                required: usd_units,
                available: account.available_usd_units,
            });
        }
        if account.available_btc_sats < btc_sats {
            return Err(MarketError::InsufficientBtc {
                required: btc_sats,
                available: account.available_btc_sats,
            });
        }

        account.available_usd_units -= usd_units;
        account.available_btc_sats -= btc_sats;

        Ok(account)
    }

    pub fn best_bid(&self) -> Option<i64> {
        self.bids.keys().next().map(|Reverse(price)| *price)
    }

    pub fn best_ask(&self) -> Option<i64> {
        self.asks.keys().next().copied()
    }

    pub fn last_price_cents(&self) -> Option<i64> {
        self.trades.last().map(|trade| trade.price_cents)
    }

    pub fn trades(&self) -> &[Trade] {
        &self.trades
    }

    pub fn recent_trades(&self, limit: usize) -> Vec<Trade> {
        self.trades.iter().rev().take(limit).cloned().collect()
    }

    /// Aggregates resting orders into price levels, best prices first.
    pub fn order_book_snapshot(&self, depth: usize) -> OrderBookSnapshot {
        let bids = self
            .bids
            .iter()
            .take(depth)
            .map(|(Reverse(price_cents), level)| BookLevel {
                price_cents: *price_cents,
                quantity_sats: aggregate_quantity(level),
            })
            .collect();

        let asks = self
            .asks
            .iter()
            .take(depth)
            .map(|(price_cents, level)| BookLevel {
                price_cents: *price_cents,
                quantity_sats: aggregate_quantity(level),
            })
            .collect();

        OrderBookSnapshot { bids, asks }
    }

    pub fn open_orders(&self, email: &str) -> Vec<Order> {
        let email = email.trim();

        self.bids
            .values()
            .chain(self.asks.values())
            .flat_map(|level| level.iter())
            .filter(|order| order.email == email)
            .cloned()
            .collect()
    }

    /// Places a limit order, rejecting it if it would cross any of the same
    /// account's resting orders.
    pub fn place_limit_order(
        &mut self,
        email: &str,
        side: Side,
        price_cents: i64,
        quantity_sats: i64,
        created_at: u64,
    ) -> Result<PlaceOrderResult, MarketError> {
        let email = email.trim();

        if price_cents <= 0 {
            return Err(MarketError::InvalidPrice);
        }
        if quantity_sats <= 0 {
            return Err(MarketError::InvalidQuantity);
        }

        let notional = notional_usd_units(price_cents, quantity_sats)?;
        let reserved_usd_units = if side == Side::Buy { notional } else { 0 };

        self.check_self_trade(email, side, price_cents)?;

        let account = self
            .accounts
            .get_mut(email)
            .ok_or_else(|| MarketError::AccountNotFound(email.to_string()))?;

        match side {
            Side::Buy => {
                if account.available_usd_units < reserved_usd_units {
                    return Err(MarketError::InsufficientUsd {
                        required: reserved_usd_units,
                        available: account.available_usd_units,
                    });
                }
                account.available_usd_units -= reserved_usd_units;
                account.locked_usd_units += reserved_usd_units;
            }
            Side::Sell => {
                if account.available_btc_sats < quantity_sats {
                    return Err(MarketError::InsufficientBtc {
                        required: quantity_sats,
                        available: account.available_btc_sats,
                    });
                }
                account.available_btc_sats -= quantity_sats;
                account.locked_btc_sats += quantity_sats;
            }
        }

        let order_id = self.next_order_id;
        self.next_order_id += 1;

        let mut order = Order {
            id: order_id,
            email: email.to_string(),
            side,
            price_cents,
            quantity_sats,
            remaining_sats: quantity_sats,
            status: OrderStatus::Open,
            created_at,
            reserved_usd_units,
        };

        let mut trades = Vec::new();
        match side {
            Side::Buy => self.match_buy(&mut order, created_at, &mut trades),
            Side::Sell => self.match_sell(&mut order, created_at, &mut trades),
        }

        if order.remaining_sats == 0 {
            order.status = OrderStatus::Filled;
            self.release_reserved_usd(&mut order);
        } else {
            order.status = if order.remaining_sats < order.quantity_sats {
                OrderStatus::PartiallyFilled
            } else {
                OrderStatus::Open
            };
            self.add_resting_order(&order);
        }

        self.trades.extend(trades.iter().cloned());

        Ok(PlaceOrderResult { order, trades })
    }

    pub fn cancel_order(&mut self, email: &str, order_id: u64) -> Result<Order, MarketError> {
        let email = email.trim();
        let Some(&(side, price_cents)) = self.order_index.get(&order_id) else {
            return Err(MarketError::OrderNotFound(order_id));
        };

        let mut order = match side {
            Side::Buy => remove_from_book(&mut self.bids, Reverse(price_cents), order_id, email)?,
            Side::Sell => remove_from_book(&mut self.asks, price_cents, order_id, email)?,
        };

        self.order_index.remove(&order_id);

        match order.side {
            Side::Buy => {
                let release = order.reserved_usd_units;
                let account = self
                    .accounts
                    .get_mut(&order.email)
                    .expect("order account must exist");
                debug_assert!(account.locked_usd_units >= release);
                account.locked_usd_units -= release;
                account.available_usd_units += release;
                order.reserved_usd_units = 0;
            }
            Side::Sell => {
                let release = order.remaining_sats;
                let account = self
                    .accounts
                    .get_mut(&order.email)
                    .expect("order account must exist");
                debug_assert!(account.locked_btc_sats >= release);
                account.locked_btc_sats -= release;
                account.available_btc_sats += release;
            }
        }

        order.status = OrderStatus::Cancelled;
        Ok(order)
    }

    fn check_self_trade(
        &self,
        email: &str,
        side: Side,
        price_cents: i64,
    ) -> Result<(), MarketError> {
        let crosses_own_order = match side {
            Side::Buy => self
                .asks
                .range(..=price_cents)
                .any(|(_, level)| level.iter().any(|order| order.email == email)),
            Side::Sell => self
                .bids
                .range(..=Reverse(price_cents))
                .any(|(_, level)| level.iter().any(|order| order.email == email)),
        };

        if crosses_own_order {
            Err(MarketError::SelfTrade)
        } else {
            Ok(())
        }
    }

    fn add_resting_order(&mut self, order: &Order) {
        match order.side {
            Side::Buy => self
                .bids
                .entry(Reverse(order.price_cents))
                .or_default()
                .push_back(order.clone()),
            Side::Sell => self
                .asks
                .entry(order.price_cents)
                .or_default()
                .push_back(order.clone()),
        }

        self.order_index
            .insert(order.id, (order.side, order.price_cents));
    }

    fn match_buy(&mut self, order: &mut Order, created_at: u64, trades: &mut Vec<Trade>) {
        while order.remaining_sats > 0 {
            let Some(&best_ask) = self.asks.keys().next() else {
                break;
            };
            if best_ask > order.price_cents {
                break;
            }

            let (mut maker, level_empty) = {
                let level = self.asks.get_mut(&best_ask).expect("ask level must exist");
                let maker = level.pop_front().expect("ask level must be non-empty");
                (maker, level.is_empty())
            };
            if level_empty {
                self.asks.remove(&best_ask);
            }

            let fill_sats = order.remaining_sats.min(maker.remaining_sats);
            self.settle_fill(order, &mut maker, best_ask, fill_sats, created_at, trades);

            if maker.remaining_sats == 0 {
                self.order_index.remove(&maker.id);
                self.release_reserved_usd(&mut maker);
            } else {
                self.asks
                    .entry(best_ask)
                    .or_default()
                    .push_front(maker);
            }
        }
    }

    fn match_sell(&mut self, order: &mut Order, created_at: u64, trades: &mut Vec<Trade>) {
        while order.remaining_sats > 0 {
            let Some(&Reverse(best_bid)) = self.bids.keys().next() else {
                break;
            };
            if best_bid < order.price_cents {
                break;
            }

            let (mut maker, level_empty) = {
                let key = Reverse(best_bid);
                let level = self.bids.get_mut(&key).expect("bid level must exist");
                let maker = level.pop_front().expect("bid level must be non-empty");
                (maker, level.is_empty())
            };
            if level_empty {
                self.bids.remove(&Reverse(best_bid));
            }

            let fill_sats = order.remaining_sats.min(maker.remaining_sats);
            self.settle_fill(order, &mut maker, best_bid, fill_sats, created_at, trades);

            if maker.remaining_sats == 0 {
                self.order_index.remove(&maker.id);
                self.release_reserved_usd(&mut maker);
            } else {
                self.bids
                    .entry(Reverse(best_bid))
                    .or_default()
                    .push_front(maker);
            }
        }
    }

    fn settle_fill(
        &mut self,
        taker: &mut Order,
        maker: &mut Order,
        price_cents: i64,
        quantity_sats: i64,
        created_at: u64,
        trades: &mut Vec<Trade>,
    ) {
        let cost = notional_unchecked(price_cents, quantity_sats);

        let (buyer_order, seller_order) = if taker.side == Side::Buy {
            (&mut *taker, &mut *maker)
        } else {
            (&mut *maker, &mut *taker)
        };

        let buyer_email = buyer_order.email.clone();
        let seller_email = seller_order.email.clone();
        let buyer_order_id = buyer_order.id;
        let seller_order_id = seller_order.id;

        {
            let buyer_account = self
                .accounts
                .get_mut(&buyer_email)
                .expect("buyer account must exist");
            debug_assert!(buyer_account.locked_usd_units >= cost);
            buyer_account.locked_usd_units -= cost;
            buyer_account.available_btc_sats += quantity_sats;
        }
        {
            let seller_account = self
                .accounts
                .get_mut(&seller_email)
                .expect("seller account must exist");
            debug_assert!(seller_account.locked_btc_sats >= quantity_sats);
            seller_account.locked_btc_sats -= quantity_sats;
            seller_account.available_usd_units += cost;
        }

        debug_assert!(buyer_order.reserved_usd_units >= cost);
        buyer_order.reserved_usd_units -= cost;
        buyer_order.remaining_sats -= quantity_sats;
        seller_order.remaining_sats -= quantity_sats;

        update_status(buyer_order);
        update_status(seller_order);

        let trade_id = self.next_trade_id;
        self.next_trade_id += 1;

        trades.push(Trade {
            id: trade_id,
            price_cents,
            quantity_sats,
            buyer_email,
            seller_email,
            buyer_order_id,
            seller_order_id,
            created_at,
        });
    }

    fn release_reserved_usd(&mut self, order: &mut Order) {
        if order.side != Side::Buy || order.reserved_usd_units == 0 {
            return;
        }

        let release = order.reserved_usd_units;
        let account = self
            .accounts
            .get_mut(&order.email)
            .expect("order account must exist");
        debug_assert!(account.locked_usd_units >= release);
        account.locked_usd_units -= release;
        account.available_usd_units += release;
        order.reserved_usd_units = 0;
    }
}

fn aggregate_quantity(level: &VecDeque<Order>) -> i64 {
    level
        .iter()
        .fold(0i64, |total, order| total.saturating_add(order.remaining_sats))
}

fn notional_usd_units(price_cents: i64, quantity_sats: i64) -> Result<i64, MarketError> {
    i64::try_from(price_cents as i128 * quantity_sats as i128)
        .map_err(|_| MarketError::AmountOverflow)
}

fn notional_unchecked(price_cents: i64, quantity_sats: i64) -> i64 {
    i64::try_from(price_cents as i128 * quantity_sats as i128)
        .expect("validated order notional must fit in i64")
}

fn update_status(order: &mut Order) {
    order.status = if order.remaining_sats == 0 {
        OrderStatus::Filled
    } else if order.remaining_sats < order.quantity_sats {
        OrderStatus::PartiallyFilled
    } else {
        OrderStatus::Open
    };
}

fn remove_from_book<K>(
    book: &mut BTreeMap<K, VecDeque<Order>>,
    key: K,
    order_id: u64,
    email: &str,
) -> Result<Order, MarketError>
where
    K: Ord + Copy,
{
    let level = book
        .get_mut(&key)
        .ok_or(MarketError::OrderNotFound(order_id))?;
    let index = level
        .iter()
        .position(|order| order.id == order_id)
        .ok_or(MarketError::OrderNotFound(order_id))?;

    if level[index].email != email {
        return Err(MarketError::OrderNotFound(order_id));
    }

    let order = level
        .remove(index)
        .expect("order index came from this level");
    if level.is_empty() {
        book.remove(&key);
    }

    Ok(order)
}

#[cfg(test)]
mod tests;
