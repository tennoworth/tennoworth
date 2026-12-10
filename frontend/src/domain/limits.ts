// Client-side mirrors of the native listing caps, which are the source of truth
// (rust/market-domain/src/limits.rs). These exist only so the UI can reject an
// out-of-range value before the round trip.
//
// Agreement is gated, not asked for: tests/fixtures/limits.json is asserted
// here (limits.test.ts) and beside the Rust constants.

// WFM's own UI cap. 999 was tried first and was too conservative - it
// silently blocked listings for maxed Arcane Energize / Galvanized
// Aptitude etc. (real prices 1500-2500p).
export const MAX_PLATINUM = 3000;
export const MIN_PLATINUM = 5;
export const MAX_PLAN_ITEMS = 50;
export const MAX_PER_TRADE = 6;
/** Units per trade for an item warframe.market does not trade in bulk. */
export const SINGLE_LOT = 1;
/** The most copies one trade of an item may move. */
export const maxLot = (bulk: boolean) => (bulk ? MAX_PER_TRADE : SINGLE_LOT);
/** Most copies the keep-copies setting or a per-item reserve may hold back. */
export const MAX_PROTECTED = 1_000_000;

/** A keep-copies count as the native reader accepts it - a whole number from 0
 *  to MAX_PROTECTED - or null. "2abc" is not 2: the native side refuses it. */
export function keepCopies(raw: unknown): number | null {
  const text = typeof raw === 'number' ? String(raw) : typeof raw === 'string' ? raw.trim() : '';
  if (!/^\d+$/.test(text)) return null;
  const n = Number(text);
  return n <= MAX_PROTECTED ? n : null;
}
