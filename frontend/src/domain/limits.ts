import { MAX_PROTECTED } from '../contracts/generated/web';
import { native } from './native';

export { MAX_PLATINUM, MIN_PLATINUM, MAX_PLAN_ITEMS, MAX_PER_TRADE, MAX_PROTECTED } from '../contracts/generated/web';

/** Most copies one trade of an item may move (limits::max_lot). */
export function maxLot(bulk: boolean): number {
  return native().web_max_lot(bulk ? 1 : 0);
}

/** A keep-copies count as the native reader accepts it - a whole number from 0
 *  to MAX_PROTECTED - or null. "2abc" is not 2: the native side refuses it. */
export function keepCopies(raw: unknown): number | null {
  const text = typeof raw === 'number' ? String(raw) : typeof raw === 'string' ? raw.trim() : '';
  if (!/^\d+$/.test(text)) return null;
  const n = Number(text);
  return n <= MAX_PROTECTED ? n : null;
}
