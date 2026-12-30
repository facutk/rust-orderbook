import { useEffect, useRef, useState } from 'react';
import usePageVisible from '../hooks/usePageVisible';
import {
  formatBtc,
  formatDecimal,
  formatPriceCents,
  formatUsd,
  notionalUsdUnits,
  parseBtcToSats,
  parsePriceToCents,
  sanitizeDecimalInput,
  toDecimalInput,
} from '../lib/money';

async function apiJson(url, options) {
  const response = await fetch(url, options);
  const body = await response.json().catch(() => null);

  if (!response.ok) {
    throw new Error(body?.error ?? `HTTP ${response.status}`);
  }

  return body;
}

function formatTime(timestamp) {
  return new Date(timestamp).toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
  });
}

function mergeTrades(current, incoming) {
  const byId = new Map(current.map((trade) => [trade.id, trade]));

  for (const trade of incoming) {
    byId.set(trade.id, trade);
  }

  return [...byId.values()].sort((a, b) => b.id - a.id);
}

function formatQty(sats) {
  return formatDecimal(sats, 8);
}

function sideLabel(side) {
  return side === 'buy' ? 'Buy' : 'Sell';
}

export default function OrderbookPage({ email }) {
  const trimmedEmail = email.trim();
  const [account, setAccount] = useState(null);
  const [accountError, setAccountError] = useState(null);
  const [book, setBook] = useState({
    bids: [],
    asks: [],
    last_price_cents: null,
  });
  const [trades, setTrades] = useState([]);
  const [openOrders, setOpenOrders] = useState([]);
  const [side, setSide] = useState('buy');
  const [price, setPrice] = useState('');
  const [quantity, setQuantity] = useState('');
  const [submitting, setSubmitting] = useState(false);
  const [cancellingId, setCancellingId] = useState(null);
  const [resetting, setResetting] = useState(false);
  const [feedback, setFeedback] = useState(null);
  const [accountRefreshKey, setAccountRefreshKey] = useState(0);
  const isPageVisible = usePageVisible();
  const emailRef = useRef(trimmedEmail);
  const seenTradeIdsRef = useRef(new Set());
  const defaultPriceSetRef = useRef(false);
  emailRef.current = trimmedEmail;

  useEffect(() => {
    if (!isPageVisible) return;

    let cancelled = false;

    function setInitialPrice(nextBook) {
      if (defaultPriceSetRef.current) return;

      const reference = nextBook.asks?.[0] ?? nextBook.bids?.[0];
      if (!reference) return;

      defaultPriceSetRef.current = true;
      setPrice(toDecimalInput(reference.price_cents, 2, { trim: false }));
    }

    async function loadBookAndTrades() {
      try {
        const [bookData, tradeData] = await Promise.all([
          apiJson('/api/orderbook'),
          apiJson('/api/trades'),
        ]);
        if (cancelled) return;

        setBook(bookData);
        setInitialPrice(bookData);
        for (const trade of tradeData) {
          seenTradeIdsRef.current.add(trade.id);
        }
        setTrades((current) => mergeTrades(current, tradeData));
      } catch (error) {
        if (!cancelled) console.error('Failed to load market:', error);
      }
    }

    loadBookAndTrades();

    const eventSource = new EventSource('/api/market/events');

    eventSource.onopen = () => {
      if (cancelled) return;
      loadBookAndTrades();
      setAccountRefreshKey((key) => key + 1);
    };

    eventSource.onmessage = (event) => {
      if (cancelled) return;

      try {
        const update = JSON.parse(event.data);
        const nextBook = {
          bids: update.bids ?? [],
          asks: update.asks ?? [],
          last_price_cents: update.last_price_cents ?? null,
        };
        setBook(nextBook);
        setInitialPrice(nextBook);

        const incoming = update.trades ?? [];
        let involvesMe = false;

        for (const trade of incoming) {
          if (seenTradeIdsRef.current.has(trade.id)) continue;
          seenTradeIdsRef.current.add(trade.id);

          const me = emailRef.current;
          if (me && (trade.buyer_email === me || trade.seller_email === me)) {
            involvesMe = true;
          }
        }

        setTrades((current) => mergeTrades(current, incoming));
        if (involvesMe) setAccountRefreshKey((key) => key + 1);
      } catch (error) {
        console.error('Failed to parse market event:', error);
      }
    };

    return () => {
      cancelled = true;
      eventSource.close();
    };
  }, [isPageVisible]);

  useEffect(() => {
    if (!trimmedEmail) {
      setAccount(null);
      setOpenOrders([]);
      setAccountError(null);
      return;
    }
    if (!isPageVisible) return;

    let cancelled = false;

    async function loadAccount() {
      setAccountError(null);

      try {
        const [accountData, ordersData] = await Promise.all([
          apiJson(`/api/account?email=${encodeURIComponent(trimmedEmail)}`),
          apiJson(`/api/orders?email=${encodeURIComponent(trimmedEmail)}`),
        ]);
        if (cancelled) return;

        setAccount(accountData);
        setOpenOrders(ordersData);
      } catch (error) {
        if (!cancelled) setAccountError(error.message);
      }
    }

    loadAccount();

    return () => {
      cancelled = true;
    };
  }, [isPageVisible, trimmedEmail, accountRefreshKey]);

  let parsedPrice = null;
  let parsedQuantity = null;
  let totalUnits = null;

  if (price.trim() !== '') {
    try {
      parsedPrice = parsePriceToCents(price);
    } catch {
      parsedPrice = null;
    }
  }
  if (quantity.trim() !== '') {
    try {
      parsedQuantity = parseBtcToSats(quantity);
    } catch {
      parsedQuantity = null;
    }
  }
  if (
    parsedPrice !== null &&
    parsedQuantity !== null &&
    parsedPrice > 0n &&
    parsedQuantity > 0n
  ) {
    totalUnits = notionalUsdUnits(parsedPrice, parsedQuantity);
  }

  const bestBid = book.bids[0] ?? null;
  const bestAsk = book.asks[0] ?? null;
  const spreadCents =
    bestBid && bestAsk
      ? BigInt(bestAsk.price_cents) - BigInt(bestBid.price_cents)
      : null;

  async function handleSubmit(event) {
    event.preventDefault();

    if (!trimmedEmail) {
      setFeedback({ type: 'error', text: 'Enter an email in the top bar first.' });
      return;
    }

    let priceCents;
    let quantitySats;
    try {
      priceCents = parsePriceToCents(price);
      quantitySats = parseBtcToSats(quantity);
      if (priceCents <= 0n) throw new Error('Price must be greater than zero.');
      if (quantitySats <= 0n) {
        throw new Error('Quantity must be greater than zero.');
      }
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
      return;
    }

    setSubmitting(true);
    setFeedback(null);

    try {
      const result = await apiJson('/api/orders', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          email: trimmedEmail,
          side,
          type: 'limit',
          price_cents: priceCents.toString(),
          quantity_sats: quantitySats.toString(),
        }),
      });

      const tradeCount = result.trades?.length ?? 0;
      setFeedback({
        type: 'success',
        text:
          tradeCount > 0
            ? `Order #${result.order.id} matched ${tradeCount} trade${tradeCount === 1 ? '' : 's'}.`
            : `Order #${result.order.id} placed.`,
      });
      setQuantity('');
      setAccountRefreshKey((key) => key + 1);
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
    } finally {
      setSubmitting(false);
    }
  }

  async function handleCancel(orderId) {
    if (!trimmedEmail) return;

    setCancellingId(orderId);
    setFeedback(null);

    try {
      await apiJson(`/api/orders/${orderId}?email=${encodeURIComponent(trimmedEmail)}`, {
        method: 'DELETE',
      });
      setFeedback({ type: 'success', text: `Order #${orderId} cancelled.` });
      setAccountRefreshKey((key) => key + 1);
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
    } finally {
      setCancellingId(null);
    }
  }

  async function handleReset() {
    if (!trimmedEmail) {
      setFeedback({ type: 'error', text: 'Enter an email in the top bar first.' });
      return;
    }

    setResetting(true);
    setFeedback(null);

    try {
      const updated = await apiJson('/api/account/faucet', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ email: trimmedEmail }),
      });
      setAccount(updated);
      setAccountError(null);
      setFeedback({ type: 'success', text: 'Demo balances reset.' });
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
    } finally {
      setResetting(false);
    }
  }

  const asksDescending = [...book.asks].reverse();
  const pricePlaceholder =
    side === 'buy'
      ? bestAsk
        ? toDecimalInput(bestAsk.price_cents, 2, { trim: false })
        : 'Limit price'
      : bestBid
        ? toDecimalInput(bestBid.price_cents, 2, { trim: false })
        : 'Limit price';

  return (
    <main className="orderbook-page">
      <header className="page-header">
        <div>
          <h1>BTC/USD Orderbook</h1>
          <p className="muted">Paper trading · in-memory market</p>
        </div>
        <div className="account-summary" aria-label="Account balances">
          {accountError ? (
            <p className="error">Account error: {accountError}</p>
          ) : account ? (
            <>
              <div className="balance">
                <span className="balance-label">Available USD</span>
                <strong>{formatUsd(account.available_usd_units)}</strong>
                <span className="balance-locked">
                  Locked {formatUsd(account.locked_usd_units)}
                </span>
              </div>
              <div className="balance">
                <span className="balance-label">Available BTC</span>
                <strong>{formatBtc(account.available_btc_sats)}</strong>
                <span className="balance-locked">
                  Locked {formatBtc(account.locked_btc_sats)}
                </span>
              </div>
            </>
          ) : (
            <p className="muted">Loading account…</p>
          )}
          <button
            type="button"
            className="secondary-button"
            onClick={handleReset}
            disabled={resetting || !trimmedEmail}
          >
            {resetting ? 'Resetting…' : 'Reset demo balances'}
          </button>
        </div>
      </header>

      <div className="trading-grid">
        <section className="panel book-panel">
          <div className="panel-header">
            <h2>Orderbook</h2>
            <div className="book-summary">
              <span>
                Last <strong>{book.last_price_cents ? formatPriceCents(book.last_price_cents) : '—'}</strong>
              </span>
              <span>
                Spread <strong>{spreadCents !== null ? formatPriceCents(spreadCents) : '—'}</strong>
              </span>
            </div>
          </div>

          <div className="book-tables">
            <table className="data-table">
              <thead>
                <tr>
                  <th>Ask price</th>
                  <th className="numeric">Size (BTC)</th>
                </tr>
              </thead>
              <tbody>
                {asksDescending.length === 0 ? (
                  <tr>
                    <td colSpan="2" className="empty-cell">No asks</td>
                  </tr>
                ) : (
                  asksDescending.map((level, index) => (
                    <tr
                      key={`ask-${level.price_cents}`}
                      className={
                        index === asksDescending.length - 1
                          ? 'ask-row best'
                          : 'ask-row'
                      }
                    >
                      <td className="numeric">{formatPriceCents(level.price_cents)}</td>
                      <td className="numeric">{formatQty(level.quantity_sats)}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>

            <div className="spread-row">
              <span>
                Best bid {bestBid ? formatPriceCents(bestBid.price_cents) : '—'}
              </span>
              <span>
                Best ask {bestAsk ? formatPriceCents(bestAsk.price_cents) : '—'}
              </span>
            </div>

            <table className="data-table">
              <thead>
                <tr>
                  <th>Bid price</th>
                  <th className="numeric">Size (BTC)</th>
                </tr>
              </thead>
              <tbody>
                {book.bids.length === 0 ? (
                  <tr>
                    <td colSpan="2" className="empty-cell">No bids</td>
                  </tr>
                ) : (
                  book.bids.map((level, index) => (
                    <tr
                      key={`bid-${level.price_cents}`}
                      className={index === 0 ? 'bid-row best' : 'bid-row'}
                    >
                      <td className="numeric">{formatPriceCents(level.price_cents)}</td>
                      <td className="numeric">{formatQty(level.quantity_sats)}</td>
                    </tr>
                  ))
                )}
              </tbody>
            </table>
          </div>
        </section>

        <section className="panel trade-panel">
          <div className="panel-header">
            <h2>Place limit order</h2>
          </div>

          <div className="side-toggle" role="group" aria-label="Order side">
            <button
              type="button"
              className={side === 'buy' ? 'buy active' : 'buy'}
              onClick={() => setSide('buy')}
            >
              Buy BTC
            </button>
            <button
              type="button"
              className={side === 'sell' ? 'sell active' : 'sell'}
              onClick={() => setSide('sell')}
            >
              Sell BTC
            </button>
          </div>

          <form className="trade-form" onSubmit={handleSubmit}>
            <label htmlFor="order-price">
              <span>Limit price (USD)</span>
              <input
                id="order-price"
                name="price"
                type="text"
                inputMode="decimal"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="none"
                spellCheck={false}
                placeholder={pricePlaceholder}
                value={price}
                onChange={(event) => {
                  setPrice(sanitizeDecimalInput(event.target.value));
                  setFeedback(null);
                }}
              />
            </label>

            <label htmlFor="order-quantity">
              <span>Quantity (BTC)</span>
              <input
                id="order-quantity"
                name="quantity"
                type="text"
                inputMode="decimal"
                autoComplete="off"
                autoCorrect="off"
                autoCapitalize="none"
                spellCheck={false}
                placeholder="0.00100000"
                value={quantity}
                onChange={(event) => {
                  setQuantity(sanitizeDecimalInput(event.target.value));
                  setFeedback(null);
                }}
              />
            </label>

            <div className="form-row">
              <span>Total (USD)</span>
              <strong>{totalUnits !== null ? formatUsd(totalUnits) : '—'}</strong>
            </div>
            <div className="form-row muted">
              <span>Available USD</span>
              <span>{account ? formatUsd(account.available_usd_units) : '—'}</span>
            </div>
            <div className="form-row muted">
              <span>Available BTC</span>
              <span>{account ? formatBtc(account.available_btc_sats) : '—'}</span>
            </div>

            <button
              type="submit"
              className={`primary-button ${side}`}
              disabled={submitting || !trimmedEmail}
            >
              {submitting ? 'Placing order…' : `${sideLabel(side)} BTC`}
            </button>
          </form>

          {feedback && (
            <p className={feedback.type === 'error' ? 'error' : 'success'} role="status">
              {feedback.text}
            </p>
          )}
        </section>
      </div>

      <div className="lower-grid">
        <section className="panel">
          <div className="panel-header">
            <h2>Open orders</h2>
          </div>

          {openOrders.length === 0 ? (
            <p className="muted empty-note">No open orders.</p>
          ) : (
            <div className="table-scroll">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Order</th>
                    <th>Side</th>
                    <th className="numeric">Price</th>
                    <th className="numeric">Remaining</th>
                    <th>Status</th>
                    <th aria-label="Actions" />
                  </tr>
                </thead>
                <tbody>
                  {openOrders.map((order) => (
                    <tr key={order.id}>
                      <td>#{order.id}</td>
                      <td className={`side-${order.side}`}>{sideLabel(order.side)}</td>
                      <td className="numeric">{formatPriceCents(order.price_cents)}</td>
                      <td className="numeric">{formatQty(order.remaining_sats)}</td>
                      <td>{order.status.replace('_', ' ')}</td>
                      <td className="numeric">
                        <button
                          type="button"
                          className="link-button"
                          onClick={() => handleCancel(order.id)}
                          disabled={cancellingId === order.id}
                        >
                          {cancellingId === order.id ? 'Cancelling…' : 'Cancel'}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>

        <section className="panel">
          <div className="panel-header">
            <h2>Recent trades</h2>
          </div>

          {trades.length === 0 ? (
            <p className="muted empty-note">No trades yet.</p>
          ) : (
            <div className="table-scroll trades-scroll">
              <table className="data-table">
                <thead>
                  <tr>
                    <th>Time</th>
                    <th className="numeric">Price</th>
                    <th className="numeric">Size</th>
                    <th>Buyer → Seller</th>
                  </tr>
                </thead>
                <tbody>
                  {trades.slice(0, 30).map((trade) => (
                    <tr key={trade.id}>
                      <td>{formatTime(trade.created_at)}</td>
                      <td className="numeric">{formatPriceCents(trade.price_cents)}</td>
                      <td className="numeric">{formatQty(trade.quantity_sats)}</td>
                      <td className="parties" title={`${trade.buyer_email} → ${trade.seller_email}`}>
                        {trade.buyer_email} → {trade.seller_email}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      </div>
    </main>
  );
}
