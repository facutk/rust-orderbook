import { useEffect, useState } from 'react';
import useCountUpBigInt from '../hooks/useCountUpBigInt';
import usePageVisible from '../hooks/usePageVisible';
import { apiJson } from '../lib/api';
import {
  formatBtc,
  formatUsd,
  SATS_PER_BTC,
  USD_UNITS_PER_USD,
} from '../lib/money';

const USD_ACTION_UNITS = 1_000n * USD_UNITS_PER_USD;
const BTC_ACTION_SATS = SATS_PER_BTC / 100n;

function CountUpBalance({ value, format }) {
  const display = useCountUpBigInt(value);
  return <strong>{format(display)}</strong>;
}

function FundingSkeleton() {
  return (
    <>
      <div
        className="funding-grid"
        role="status"
        aria-busy="true"
        aria-label="Loading account"
      >
        {[
          { label: 'USD', tag: 'Paper dollars' },
          { label: 'BTC', tag: 'Paper bitcoin' },
        ].map((card) => (
          <section
            key={card.label}
            className="panel funding-card"
            aria-hidden="true"
          >
            <div className="panel-header">
              <h2>{card.label}</h2>
              <span className="funding-tag">{card.tag}</span>
            </div>
            <div className="funding-balance">
              <span className="skeleton skeleton-label" />
              <span className="skeleton skeleton-balance" />
              <span className="skeleton skeleton-locked" />
            </div>
            <span className="skeleton skeleton-button" />
          </section>
        ))}
      </div>

      <section className="panel funding-reset-panel" aria-hidden="true">
        <div className="funding-skeleton-copy">
          <span className="skeleton skeleton-reset-title" />
          <span className="skeleton skeleton-reset-text" />
        </div>
        <span className="skeleton skeleton-button skeleton-reset-button" />
      </section>
    </>
  );
}

const COPY = {
  deposit: {
    title: 'Deposit paper funds',
    subtitle: 'Add demo USD or BTC instantly · no real money involved',
    endpoint: '/api/account/deposit',
    verb: 'Deposit',
    pastVerb: 'Deposited',
    busyVerb: 'Depositing',
  },
  withdraw: {
    title: 'Withdraw paper funds',
    subtitle:
      'Remove available demo USD or BTC · locked funds stay reserved for open orders',
    endpoint: '/api/account/withdraw',
    verb: 'Withdraw',
    pastVerb: 'Withdrew',
    busyVerb: 'Withdrawing',
  },
};

export default function FundingPage({ email, mode }) {
  const copy = COPY[mode];
  const trimmedEmail = email.trim();
  const [account, setAccount] = useState(null);
  const [accountError, setAccountError] = useState(null);
  const [busyAction, setBusyAction] = useState(null);
  const [feedback, setFeedback] = useState(null);
  const isPageVisible = usePageVisible();

  useEffect(() => {
    setFeedback(null);
  }, [mode, trimmedEmail]);

  useEffect(() => {
    if (!trimmedEmail) {
      setAccount(null);
      setAccountError(null);
      return;
    }
    if (!isPageVisible) return;

    let cancelled = false;

    async function loadAccount() {
      setAccountError(null);

      try {
        const accountData = await apiJson(
          `/api/account?email=${encodeURIComponent(trimmedEmail)}`,
        );
        if (!cancelled) setAccount(accountData);
      } catch (error) {
        if (!cancelled) setAccountError(error.message);
      }
    }

    loadAccount();

    return () => {
      cancelled = true;
    };
  }, [isPageVisible, trimmedEmail]);

  async function handleAction(asset) {
    if (!trimmedEmail) {
      setFeedback({ type: 'error', text: 'Enter an email in the top bar first.' });
      return;
    }

    setBusyAction(`${mode}-${asset}`);
    setFeedback(null);

    try {
      const body =
        asset === 'usd'
          ? { email: trimmedEmail, usd_units: USD_ACTION_UNITS.toString() }
          : { email: trimmedEmail, btc_sats: BTC_ACTION_SATS.toString() };
      const updated = await apiJson(copy.endpoint, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(body),
      });
      setAccount(updated);
      setAccountError(null);
      setFeedback({
        type: 'success',
        text:
          asset === 'usd'
            ? `${copy.pastVerb} ${formatUsd(USD_ACTION_UNITS)}.`
            : `${copy.pastVerb} ${formatBtc(BTC_ACTION_SATS)}.`,
      });
    } catch (error) {
      setFeedback({ type: 'error', text: error.message });
    } finally {
      setBusyAction(null);
    }
  }

  async function handleReset() {
    if (!trimmedEmail) {
      setFeedback({ type: 'error', text: 'Enter an email in the top bar first.' });
      return;
    }

    setBusyAction('reset');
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
      setBusyAction(null);
    }
  }

  return (
    <main className="funding-page">
      <header className="page-header">
        <div>
          <h1>{copy.title}</h1>
          <p className="muted">{copy.subtitle}</p>
        </div>
      </header>

      {!trimmedEmail ? (
        <section className="panel">
          <p className="muted empty-note">Enter an email in the top bar to manage funds.</p>
        </section>
      ) : accountError ? (
        <section className="panel">
          <p className="error">Account error: {accountError}</p>
        </section>
      ) : !account ? (
        <FundingSkeleton />
      ) : (
        <>
          <div className="funding-grid">
            <section className="panel funding-card">
              <div className="panel-header">
                <h2>USD</h2>
                <span className="funding-tag">Paper dollars</span>
              </div>
              <div className="funding-balance">
                <span className="balance-label">Available USD</span>
                <CountUpBalance
                  key={`usd-${trimmedEmail}`}
                  value={account.available_usd_units}
                  format={formatUsd}
                />
                <span className="balance-locked">
                  Locked {formatUsd(account.locked_usd_units)}
                </span>
              </div>
              <button
                type="button"
                className="primary-button"
                onClick={() => handleAction('usd')}
                disabled={busyAction !== null}
              >
                {busyAction === `${mode}-usd`
                  ? `${copy.busyVerb}…`
                  : `${copy.verb} $1,000`}
              </button>
            </section>

            <section className="panel funding-card">
              <div className="panel-header">
                <h2>BTC</h2>
                <span className="funding-tag">Paper bitcoin</span>
              </div>
              <div className="funding-balance">
                <span className="balance-label">Available BTC</span>
                <CountUpBalance
                  key={`btc-${trimmedEmail}`}
                  value={account.available_btc_sats}
                  format={formatBtc}
                />
                <span className="balance-locked">
                  Locked {formatBtc(account.locked_btc_sats)}
                </span>
              </div>
              <button
                type="button"
                className="primary-button"
                onClick={() => handleAction('btc')}
                disabled={busyAction !== null}
              >
                {busyAction === `${mode}-btc`
                  ? `${copy.busyVerb}…`
                  : `${copy.verb} 0.01 BTC`}
              </button>
            </section>
          </div>

          {mode === 'deposit' ? (
            <section className="panel funding-reset-panel">
              <div>
                <h2>Reset demo balances</h2>
                <p className="muted">
                  Restores $1,000.00 and the starting BTC equivalent. Cancel open
                  orders first.
                </p>
              </div>
              <button
                type="button"
                className="secondary-button"
                onClick={handleReset}
                disabled={busyAction !== null}
              >
                {busyAction === 'reset' ? 'Resetting…' : 'Reset demo balances'}
              </button>
            </section>
          ) : (
            <section className="panel funding-reset-panel">
              <div>
                <h2>Before you withdraw</h2>
                <p className="muted">
                  Only available balances can be withdrawn. Open orders keep
                  funds locked.
                </p>
              </div>
              <span className="funding-side-note">Paper funds only</span>
            </section>
          )}

          {feedback && (
            <p className={feedback.type === 'error' ? 'error' : 'success'} role="status">
              {feedback.text}
            </p>
          )}
        </>
      )}
    </main>
  );
}
