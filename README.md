# rust-orderbook

An in-memory BTC/USD paper-trading orderbook built with Rust, Axum, and React.

**Live demo:** [https://orderbook.gighub.com.ar/](https://orderbook.gighub.com.ar/)

The market state lives in memory and resets whenever the server restarts. This is a paper-trading demo — no real money or exchange connectivity is involved.

## Features

- Price-time priority limit order matching
- Partial fills, order cancellation, and locked balance accounting
- Self-trade prevention
- Exact integer money model: USD in `1e-10` USD units, BTC in satoshis, prices in cents per BTC
- Real-time orderbook, trades, and balances over Server-Sent Events (SSE)
- Demo accounts with `$1,000` plus the equivalent BTC at the startup price
- Deposit and Withdraw pages with quick paper USD/BTC actions and a demo balance reset
- Seed liquidity from a demo market maker: 8 bid and 8 ask levels with randomized sizes
- BTC/USD starting price fetched at startup from Coinbase Spot, with a Kraken fallback and a fixed offline fallback
- Simple shared chat demo at `/#/chat`
- Optional Google sign-in button that fills the demo identity email
- Automatic reload when a new build is deployed and the page resumes
- Light, responsive React UI using exact BigInt money helpers in the browser

## Project layout

```text
src/
  main.rs            Axum HTTP/SSE server, startup seeding, DTO serialization
  market.rs          Matching engine, accounts, balances, orders, trades
  market/tests.rs    Matching engine and faucet tests
  math.rs            Small helper from the initial app scaffold
frontend/
  src/App.jsx        HashRouter navigation, identity state, footer
  src/pages/         OrderbookPage, FundingPage, and ChatPage
  src/lib/money.js   BigInt decimal parsing/formatting helpers
  src/lib/googleAuth.js  Google Identity Services loader and email lookup
  src/styles.css     Neutral light theme and responsive layout
```

## How the money model works

All money is represented as integers internally and as decimal strings in API requests and responses. No floating-point values are used for monetary calculations.

| Quantity | Unit | Example |
| --- | --- | --- |
| USD balance | `1e-10` USD (`10,000,000,000` units per dollar) | `$1,000.00` = `"10000000000000"` |
| BTC quantity | satoshis (`100,000,000` sats per BTC) | `0.01 BTC` = `"1000000"` |
| Price | cents per BTC | `$48,054.40` = `"4805440"` |

The notional value of an order is `price_cents * quantity_sats`, which is exact in `1e-10` USD units.

## Running locally

Prerequisites:

- Rust (edition 2024)
- Node.js and npm

Build the frontend first so the Rust server can serve the static assets:

```bash
cd frontend
npm install
npm run build
cd ..
cargo run --locked
```

Then open [http://127.0.0.1:3000/](http://127.0.0.1:3000/).

For frontend development with hot reload, run the backend and Vite separately:

```bash
cargo run --locked
```

```bash
cd frontend
npm run dev
```

Vite proxies `/status` and `/api/*` to `http://127.0.0.1:3000`. Open the Vite dev server URL (usually `http://localhost:5173/`).

### Configuration

| Variable | Default | Description |
| --- | --- | --- |
| `BIND_ADDR` | `127.0.0.1:3000` | Address and port for the Axum server |
| `FRONTEND_DIST` | `frontend/dist` | Directory containing the built frontend |
| `GIT_SHA` | `dev` | Git commit returned by `/status`; set automatically by the Docker workflow |
| `STARTING_PRICE_CENTS` | fetched at startup | Override the starting BTC price in integer cents |
| `STARTING_PRICE_USD` | fetched at startup | Override the starting BTC price as a decimal USD string |
| `VITE_GOOGLE_CLIENT_ID` | empty | Frontend build-time Google OAuth Web Client ID; enables the Google sign-in button |

If neither price override is set, the server tries Coinbase Spot, then Kraken, then falls back to `$100,000.00` if both requests fail. The chosen price and source are printed on startup, along with the computed demo BTC grant.

To enable Google sign-in locally, create a Google OAuth **Web application** client with `http://localhost:5173` and your production origin added under **Authorized JavaScript origins**, then put its Client ID in `frontend/.env.local`:

```bash
VITE_GOOGLE_CLIENT_ID=your-client-id.apps.googleusercontent.com
```

For deployments built by GitHub Actions, add a repository variable named `VITE_GOOGLE_CLIENT_ID` with the same value. The button is hidden for addresses already ending in `@gmail.com` and when no Client ID is configured.

### Tests and checks

```bash
cargo test --locked
cargo build --locked
cd frontend && npm run build
```

## API overview

All monetary fields are decimal strings of the integer base units described above.

| Method | Path | Description |
| --- | --- | --- |
| `GET` | `/status` | Health check with `status` and `git_sha` |
| `GET` | `/api/account?email=...` | Get an account, creating it with demo balances if needed |
| `POST` | `/api/account/deposit` | Add paper USD and/or BTC to available balances |
| `POST` | `/api/account/withdraw` | Remove available paper USD and/or BTC |
| `POST` | `/api/account/faucet` | Reset demo balances when no open orders exist |
| `GET` | `/api/orderbook` | Current orderbook snapshot and last trade price |
| `GET` | `/api/orders?email=...` | List a user's open orders |
| `POST` | `/api/orders` | Place a limit order |
| `DELETE` | `/api/orders/{id}?email=...` | Cancel an open order |
| `GET` | `/api/trades` | Recent trades |
| `GET` | `/api/market/events` | SSE stream of full market snapshots and new trades |
| `GET` | `/api/messages` | Chat message history |
| `POST` | `/api/message` | Send a chat message |
| `GET` | `/api/events` | SSE stream of new chat messages |

Example limit order request:

```bash
curl -X POST http://127.0.0.1:3000/api/orders \
  -H 'Content-Type: application/json' \
  -d '{
    "email": "demo@example.com",
    "side": "buy",
    "type": "limit",
    "price_cents": "4800000",
    "quantity_sats": "1000000"
  }'
```

`side` is `"buy"` or `"sell"`. Only `"limit"` orders are supported. Errors are returned as `{ "error": "..." }` with an appropriate HTTP status code.

## Docker

The provided `Dockerfile` builds the frontend with Node, compiles the Rust release binary, and produces a slim Debian runtime image:

```bash
docker build \
  --build-arg GIT_SHA=$(git rev-parse HEAD) \
  --build-arg VITE_GOOGLE_CLIENT_ID=your-client-id.apps.googleusercontent.com \
  -t rust-orderbook .
docker run --rm -p 3000:3000 rust-orderbook
```

The container listens on `0.0.0.0:3000` by default. The GitHub Actions workflow in `.github/workflows/docker-image.yml` builds and publishes the image to GHCR and deploys it on pushes to `main`.

## Limitations

- In-memory state only; balances, orders, trades, and chat history are lost on restart
- Limit orders only
- No authentication; the email field is only a demo identity (Google sign-in is just a shortcut to fill in a Google email address)
- No market-data feed after startup; the book is driven by seeded liquidity and user orders
- No real money or exchange integration
