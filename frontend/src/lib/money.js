// All money values are exact integers over the wire and in JavaScript.
// Never use Number/parseFloat/toFixed for monetary values.

export const USD_UNITS_PER_USD = 10_000_000_000n;
export const USD_UNITS_PER_CENT = 100_000_000n;
export const SATS_PER_BTC = 100_000_000n;

function pow10(exp) {
  return 10n ** BigInt(exp);
}

function assertInteger(value, name = 'value') {
  if (typeof value === 'bigint') return value;

  if (typeof value === 'string' && /^-?\d+$/.test(value.trim())) {
    return BigInt(value.trim());
  }

  throw new Error(`${name} must be an integer or integer string`);
}

function groupThousands(whole) {
  return whole.replace(/\B(?=(\d{3})+(?!\d))/g, ',');
}

/**
 * Keeps only digits, dots, and commas from a raw text input. Commas are
 * accepted because mobile decimal keyboards use the device locale separator.
 */
export function sanitizeDecimalInput(input) {
  if (typeof input !== 'string') return '';
  return input.replace(/[^\d.,]/g, '');
}

/**
 * Normalizes decimal input using either "." or "," as the decimal separator,
 * and tolerates common thousands grouping such as "1,000.50" or "1.000,50".
 */
function normalizeDecimalString(input) {
  const value = input.trim().replace(/\s+/g, '');
  if (!value) return '';

  const dotCount = (value.match(/\./g) || []).length;
  const commaCount = (value.match(/,/g) || []).length;

  if (commaCount === 0) {
    return value;
  }

  if (dotCount === 0) {
    if (commaCount === 1) {
      return value.replace(',', '.');
    }
    if (/^\d{1,3}(?:,\d{3})+$/.test(value)) {
      return value.replace(/,/g, '');
    }
    return value;
  }

  if (value.lastIndexOf(',') > value.lastIndexOf('.')) {
    if (/^\d{1,3}(?:\.\d{3})*,\d*$/.test(value)) {
      return value.replace(/\./g, '').replace(',', '.');
    }
    return value;
  }

  if (/^\d{1,3}(?:,\d{3})*\.\d*$/.test(value)) {
    return value.replace(/,/g, '');
  }

  return value;
}

/**
 * Parses a non-negative decimal string into an integer scaled by 10^decimals.
 * Throws if the input is empty, negative, malformed, or has too many decimals.
 */
export function parseDecimal(input, decimals) {
  if (typeof input !== 'string') {
    throw new Error('Amount must be a string');
  }

  const normalized = normalizeDecimalString(input);
  if (!/^(?:\d+(?:\.\d*)?|\.\d+)$/.test(normalized)) {
    throw new Error('Enter a valid non-negative number');
  }

  const [wholePart = '', fractionPart = ''] = normalized.split('.');
  const whole = wholePart === '' ? '0' : wholePart;

  if (fractionPart.length > decimals) {
    throw new Error(`Use at most ${decimals} decimal place${decimals === 1 ? '' : 's'}`);
  }

  const fraction = fractionPart.padEnd(decimals, '0');
  return BigInt(whole + fraction);
}

/** "100000.50" -> 10000050n (cents per BTC). */
export function parsePriceToCents(input) {
  return parseDecimal(input, 2);
}

/** "0.10000000" -> 10000000n (satoshis). */
export function parseBtcToSats(input) {
  return parseDecimal(input, 8);
}

/** "1000.25" -> 10002500000000n (1e-10 USD units). */
export function parseUsdToUnits(input) {
  return parseDecimal(input, 10);
}

/**
 * price_cents * quantity_sats is exact in 1e-10 USD units:
 * (1e-2 USD / BTC) * (1e-8 BTC) = 1e-10 USD.
 */
export function notionalUsdUnits(priceCents, quantitySats) {
  return assertInteger(priceCents, 'priceCents') * assertInteger(quantitySats, 'quantitySats');
}

/** Formats an already-scaled integer with exactly `decimals` fractional digits. */
export function formatDecimal(value, decimals, { grouping = true, trim = false } = {}) {
  const scaled = assertInteger(value);
  const negative = scaled < 0n;
  const absolute = negative ? -scaled : scaled;

  const scale = pow10(decimals);
  const whole = (absolute / scale).toString();
  const fraction = (absolute % scale).toString().padStart(decimals, '0');
  const trimmedFraction = trim ? fraction.replace(/0+$/, '') : fraction;

  const wholeText = grouping ? groupThousands(whole) : whole;
  const sign = negative ? '-' : '';
  return trimmedFraction ? `${sign}${wholeText}.${trimmedFraction}` : `${sign}${wholeText}`;
}

function formatRounded(value, sourceDecimals, targetDecimals, options) {
  const scaled = assertInteger(value);
  if (targetDecimals >= sourceDecimals) {
    return formatDecimal(scaled * pow10(targetDecimals - sourceDecimals), targetDecimals, options);
  }

  const scale = pow10(sourceDecimals - targetDecimals);
  const negative = scaled < 0n;
  const absolute = negative ? -scaled : scaled;
  const rounded = (absolute + scale / 2n) / scale;
  return formatDecimal(negative ? -rounded : rounded, targetDecimals, options);
}

/** 1e-10 USD units -> "$100,000.00". Rounds to 2 decimal places by default. */
export function formatUsd(units, fractionDigits = 2, options = {}) {
  const body = formatRounded(units, 10, fractionDigits, options);
  return body.startsWith('-') ? `-$${body.slice(1)}` : `$${body}`;
}

/** Cents per BTC -> "$100,000.00". */
export function formatPriceCents(priceCents) {
  return formatUsd(assertInteger(priceCents, 'priceCents') * USD_UNITS_PER_CENT);
}

/** Satoshis -> "1.00000000 BTC". */
export function formatBtc(sats, fractionDigits = 8, options = {}) {
  return `${formatRounded(sats, 8, fractionDigits, options)} BTC`;
}

/** Converts a scaled integer to a plain decimal input string (no grouping/suffix). */
export function toDecimalInput(value, decimals, { trim = true } = {}) {
  return formatDecimal(value, decimals, { grouping: false, trim });
}
