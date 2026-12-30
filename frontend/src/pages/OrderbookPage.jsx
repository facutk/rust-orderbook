import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import DepthChart from '../components/DepthChart';
import usePageVisible from '../hooks/usePageVisible';
import { BACKEND_RECONNECTED_EVENT } from '../hooks/useVersionCheck';
import { apiJson } from '../lib/api';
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
  USD_UNITS_PER_USD,
} from '../lib/money';

const MIN_ORDER_USD_UNITS = 5n * USD_UNITS_PER_USD;
const PRICE_STEP_CENTS = 10_000n;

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

function FlashValue({ as: Tag = 'span', className, value }) {
  const previousValueRef = useRef(value);
  const [flashCount, setFlashCount] = useState(0);

  useLayoutEffect(() => {
    if (previousValueRef.current === value) return;
    previousValueRef.current = value;
    setFlashCount((count) => count + 1);
  }, [value]);

  return (
    <Tag
      key={flashCount}
      className={flashCount > 0 ? `${className} flash` : className}
    >
      {value}
    </Tag>
  );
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
  const [feedback, setFeedback] = useState(null);
  const [toast, setToast] = useState(null);
  const [accountRefreshKey, setAccountRefreshKey] = useState(0);
  const isPageVisible = usePageVisible();
  const emailRef = useRef(trimmedEmail);
  const seenTradeIdsRef = useRef(new Set());
  const defaultPriceSetRef = useRef(false);
  const toastTimerRef = useRef(null);
  emailRef.current = trimmedEmail;

  useEffect(() => {
    return () => window.clearTimeout(toastTimerRef.current);
  }, []);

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
      window.dispatchEvent(new Event(BACKEND_RECONNECTED_EVENT));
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

  const referencePriceCents =
    side === 'buy'
      ? bestAsk?.price_cents ?? book.last_price_cents
      : bestBid?.price_cents ?? book.last_price_cents;
  const hasEnteredPrice = price.trim() !== '';
  let quickFillPriceCents = null;
  if (hasEnteredPrice) {
    if (parsedPrice !== null && parsedPrice > 0n) {
      quickFillPriceCents = parsedPrice;
    }
  } else if (referencePriceCents) {
    quickFillPriceCents = BigInt(referencePriceCents);
  }

  const priceStepBaseCents =
    parsedPrice !== null && parsedPrice > 0n
      ? parsedPrice
      : referencePriceCents
        ? BigInt(referencePriceCents)
        : null;
  const canDecreasePrice =
    priceStepBaseCents !== null && priceStepBaseCents > 1n;
  const canIncreasePrice = priceStepBaseCents !== null;

  let maxQuantitySats = null;
  if (account && quickFillPriceCents !== null) {
    maxQuantitySats =
      side === 'buy'
        ? BigInt(account.available_usd_units) / quickFillPriceCents
        : BigInt(account.available_btc_sats);
  }

  let minQuantitySats = null;
  if (quickFillPriceCents !== null) {
    minQuantitySats =
      (MIN_ORDER_USD_UNITS + quickFillPriceCents - 1n) / quickFillPriceCents;
  }

  const midQuantitySats =
    maxQuantitySats !== null ? maxQuantitySats / 2n : null;
  const canFillMin =
    minQuantitySats !== null &&
    maxQuantitySats !== null &&
    minQuantitySats > 0n &&
    minQuantitySats <= maxQuantitySats;
  const canFillMid = midQuantitySats !== null && midQuantitySats > 0n;
  const canFillMax = maxQuantitySats !== null && maxQuantitySats > 0n;

  function adjustPrice(direction) {
    if (priceStepBaseCents === null) return;

    const nextCents =
      direction === 'up'
        ? priceStepBaseCents + PRICE_STEP_CENTS
        : priceStepBaseCents - PRICE_STEP_CENTS;
    const clampedCents = nextCents > 0n ? nextCents : 1n;
    setPrice(toDecimalInput(clampedCents, 2, { trim: false }));
    setFeedback(null);
  }

  function handlePriceKeyDown(event) {
    if (event.key === 'ArrowUp') {
      event.preventDefault();
      adjustPrice('up');
    } else if (event.key === 'ArrowDown') {
      event.preventDefault();
      adjustPrice('down');
    }
  }

  function applyQuantityPreset(preset) {
    const sats =
      preset === 'min'
        ? minQuantitySats
        : preset === 'mid'
          ? midQuantitySats
          : maxQuantitySats;

    if (sats === null || sats <= 0n) return;

    if (!hasEnteredPrice && quickFillPriceCents !== null) {
      setPrice(toDecimalInput(quickFillPriceCents, 2, { trim: false }));
    }
    setQuantity(toDecimalInput(sats, 8, { trim: true }));
    setFeedback(null);
  }

  function showToast(text) {
    window.clearTimeout(toastTimerRef.current);
    setToast(text);
    toastTimerRef.current = window.setTimeout(() => {
      setToast(null);
      toastTimerRef.current = null;
    }, 3500);
  }

  function dismissToast() {
    window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = null;
    setToast(null);
  }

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
      showToast(
        tradeCount > 0
          ? `Order #${result.order.id} matched ${tradeCount} trade${tradeCount === 1 ? '' : 's'}.`
          : `Order #${result.order.id} placed.`,
      );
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
      showToast(`Order #${orderId} cancelled.`);
      setAccountRefreshKey((key) => key + 1);
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
    } finally {
      setCancellingId(null);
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
                <FlashValue
                  as="strong"
                  className="balance-value"
                  value={formatUsd(account.available_usd_units)}
                />
                <FlashValue
                  className="balance-locked balance-value"
                  value={`Locked ${formatUsd(account.locked_usd_units)}`}
                />
              </div>
              <div className="balance">
                <span className="balance-label">Available BTC</span>
                <FlashValue
                  as="strong"
                  className="balance-value"
                  value={formatBtc(account.available_btc_sats)}
                />
                <FlashValue
                  className="balance-locked balance-value"
                  value={`Locked ${formatBtc(account.locked_btc_sats)}`}
                />
              </div>
            </>
          ) : (
            <p className="muted">Loading account…</p>
          )}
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

          <DepthChart bids={book.bids} asks={book.asks} />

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
            <div className="price-field">
              <label htmlFor="order-price">Limit price (USD)</label>
              <div className="price-control">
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
                  onKeyDown={handlePriceKeyDown}
                  onChange={(event) => {
                    setPrice(sanitizeDecimalInput(event.target.value));
                    setFeedback(null);
                  }}
                />
                <button
                  type="button"
                  className="price-step"
                  onClick={() => adjustPrice('down')}
                  disabled={!canDecreasePrice}
                  title="Decrease price by $100"
                  aria-label="Decrease price by 100 dollars"
                >
                  −
                </button>
                <button
                  type="button"
                  className="price-step"
                  onClick={() => adjustPrice('up')}
                  disabled={!canIncreasePrice}
                  title="Increase price by $100"
                  aria-label="Increase price by 100 dollars"
                >
                  +
                </button>
              </div>
            </div>

            <div className="quantity-field">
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
              <div
                className="quick-fill"
                role="group"
                aria-label="Quick fill quantity"
              >
                <button
                  type="button"
                  onClick={() => applyQuantityPreset('min')}
                  disabled={!canFillMin}
                  title="Set quantity to $5 equivalent"
                  aria-label="Set quantity to 5 USD equivalent"
                >
                  Min
                </button>
                <button
                  type="button"
                  onClick={() => applyQuantityPreset('mid')}
                  disabled={!canFillMid}
                  title="Set quantity to half of available"
                  aria-label="Set quantity to half of available"
                >
                  Mid
                </button>
                <button
                  type="button"
                  onClick={() => applyQuantityPreset('max')}
                  disabled={!canFillMax}
                  title="Set quantity to maximum available"
                  aria-label="Set quantity to maximum available"
                >
                  Max
                </button>
              </div>
            </div>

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

      {toast && (
        <div className="toast" role="status">
          <span className="toast-icon" aria-hidden="true">
            ✓
          </span>
          <span className="toast-message">{toast}</span>
          <button
            type="button"
            className="toast-close"
            onClick={dismissToast}
            aria-label="Dismiss notification"
          >
            ×
          </button>
        </div>
      )}
    </main>
  );
}
