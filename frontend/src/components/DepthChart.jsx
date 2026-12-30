import { formatBtc, formatPriceCents } from '../lib/money';

const VIEW_SIZE = 100;
const X_PADDING = 2;
const Y_TOP = 8;
const Y_BOTTOM = 96;

function formatCoord(value) {
  return value.toFixed(2);
}

export default function DepthChart({ bids, asks }) {
  const bidLevels = [];
  let bidCumulative = 0n;
  for (const level of bids) {
    bidCumulative += BigInt(level.quantity_sats);
    bidLevels.push({
      price: BigInt(level.price_cents),
      cumulative: bidCumulative,
    });
  }

  const askLevels = [];
  let askCumulative = 0n;
  for (const level of asks) {
    askCumulative += BigInt(level.quantity_sats);
    askLevels.push({
      price: BigInt(level.price_cents),
      cumulative: askCumulative,
    });
  }

  if (bidLevels.length === 0 && askLevels.length === 0) {
    return <p className="muted empty-note depth-empty">No depth yet.</p>;
  }

  const orderedBids = [...bidLevels].reverse();
  const prices = [...orderedBids, ...askLevels].map((level) => level.price);
  const minPrice = prices.reduce((min, price) =>
    price < min ? price : min,
  );
  const maxPrice = prices.reduce((max, price) =>
    price > max ? price : max,
  );
  const priceSpan = maxPrice - minPrice;
  const maxCumulative =
    bidCumulative > askCumulative ? bidCumulative : askCumulative;

  const xOf = (price) => {
    if (priceSpan <= 0n) return VIEW_SIZE / 2;
    const scaled = Number(((price - minPrice) * 9600n) / priceSpan) / 100;
    return X_PADDING + scaled;
  };
  const yOf = (cumulative) => {
    if (maxCumulative <= 0n) return Y_BOTTOM;
    const scaled =
      Number((cumulative * BigInt((Y_BOTTOM - Y_TOP) * 100)) / maxCumulative) /
      100;
    return Y_BOTTOM - scaled;
  };

  function buildPaths(levels) {
    if (levels.length === 0) return null;

    const firstX = formatCoord(xOf(levels[0].price));
    let line = `M ${firstX} ${formatCoord(yOf(levels[0].cumulative))}`;

    for (let index = 1; index < levels.length; index += 1) {
      const level = levels[index];
      line += ` H ${formatCoord(xOf(level.price))} V ${formatCoord(
        yOf(level.cumulative),
      )}`;
    }

    const lastX = formatCoord(xOf(levels[levels.length - 1].price));
    const area = `${line} V ${Y_BOTTOM} L ${firstX} ${Y_BOTTOM} Z`;
    return { line, area };
  }

  const bidPaths = buildPaths(orderedBids);
  const askPaths = buildPaths(askLevels);

  const bestBidPrice =
    bidLevels.length > 0 ? BigInt(bids[0].price_cents) : null;
  const bestAskPrice =
    askLevels.length > 0 ? BigInt(asks[0].price_cents) : null;
  const midPrice =
    bestBidPrice !== null && bestAskPrice !== null
      ? (bestBidPrice + bestAskPrice) / 2n
      : null;

  const description = `Orderbook depth: bids ${formatBtc(
    bidCumulative,
    4,
  )}, asks ${formatBtc(askCumulative, 4)}`;

  return (
    <div className="depth-chart">
      <div className="depth-legend">
        <span className="depth-bid">Bids {formatBtc(bidCumulative, 4)}</span>
        <span className="depth-ask">Asks {formatBtc(askCumulative, 4)}</span>
      </div>
      <svg
        className="depth-svg"
        viewBox={`0 0 ${VIEW_SIZE} ${VIEW_SIZE}`}
        preserveAspectRatio="none"
        role="img"
        aria-label={description}
      >
        {bidPaths && (
          <>
            <path className="depth-area bid" d={bidPaths.area} />
            <path
              className="depth-line bid"
              d={bidPaths.line}
              vectorEffect="non-scaling-stroke"
            />
          </>
        )}
        {askPaths && (
          <>
            <path className="depth-area ask" d={askPaths.area} />
            <path
              className="depth-line ask"
              d={askPaths.line}
              vectorEffect="non-scaling-stroke"
            />
          </>
        )}
      </svg>
      <div className="depth-axis">
        <span>{formatPriceCents(minPrice)}</span>
        {midPrice !== null && <span>Mid {formatPriceCents(midPrice)}</span>}
        <span>{formatPriceCents(maxPrice)}</span>
      </div>
    </div>
  );
}
