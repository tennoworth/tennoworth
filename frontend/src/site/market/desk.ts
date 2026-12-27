import type { Market } from '../../contracts/data';
import type { BoardAnswer, SellBoard } from '../../contracts/generated/domain';
import type { BrowseRow } from '../../domain/market-browse';
import { saleValue } from '../../domain/sale-value';
import { slowToSell } from '../../domain/slow-to-sell';
import { utcDay } from '../../features/calendar/time';
import { DEAR_PLAT } from '../../domain/sell-priority';
import { plat } from '../../ui/format';

/** One item as the desk shows it: its row, and everything its story needs. */
export interface DeskRow extends BrowseRow {
  /** What a copy would likely sell for, the value the app gives it. */
  price: number | null;
  /** The latest daily median; null with no trade in 48 hours, when the latest
   *  can be weeks old. */
  latest: number | null;
  low90: number | null;
  high90: number | null;
  /** Set on a mod or arcane, whose every other figure, the advice included,
   *  is for an unranked copy. The full-rank price is priced as `price` is. */
  maxed: { rank: number; price: number | null } | null;
}

const positive = (n: unknown): number | null => typeof n === 'number' && Number.isFinite(n) && n > 0 ? n : null;

export function deskRow(market: Market, row: BrowseRow): DeskRow {
  const entry = market.items[row.slug];
  const quiet = !(row.vol > 0);
  const ranked = entry?.ranked, rank = ranked?.rank ?? entry?.max_rank;
  const low = positive(entry?.donch_bot_90d), high = positive(entry?.donch_top_90d);
  return {
    ...row,
    price: saleValue(entry),
    latest: quiet ? null : positive(entry?.median_now),
    // One or two sales are no price move.
    deltaPct: slowToSell(row.vol) ? null : row.deltaPct,
    maxed: rank ? { rank, price: ranked ? saleValue(ranked) : null } : null,
    low90: low != null && high != null && high > low ? low : null,
    high90: low != null && high != null && high > low ? high : null,
  };
}

export interface PartsSale { total: number; sales: number }

/** What a set's parts sell for one by one. Null when any part has no
 *  price or no known quantity: a partial total would undersell the parts. */
export function partsSale(market: Market, row: DeskRow): PartsSale | null {
  const parts = market.set_to_parts?.[row.slug]?.parts;
  if (!parts?.length || row.price == null) return null;
  let total = 0, sales = 0;
  for (const part of parts) {
    const price = saleValue(market.items[part.slug]);
    if (price == null || !part.quantity) return null;
    total += price * part.quantity;
    sales += part.quantity;
  }
  return { total, sales };
}

const WEEK_MS = 7 * 86_400_000;

/** The snapshot's advice while it still holds. A price's place in its range
 *  and a prime's days since release both move within a week, so older advice
 *  is withdrawn; a Resurgence that has ended since takes its own with it. */
export function currentBoard(market: Market, now: number): SellBoard | null {
  const board = market.sell_board;
  if (!board || !(now - Date.parse(market.updated_at) < WEEK_MS)) return null;
  const rotation = market.calendar?.resurgence_current?.to;
  // The answer keeps the end's day; the rotation itself knows the hour.
  const endOf = (day: string) => rotation?.startsWith(day) ? Date.parse(rotation) : Date.parse(`${day}T00:00:00Z`) + 86_400_000;
  const over = ({ cause }: BoardAnswer) => (cause?.kind === 'reprint' || cause?.kind === 'relic_reprint') && endOf(cause.until) <= now;
  const answers = Object.fromEntries(Object.entries(board.answers).filter(([, answer]) => !over(answer)));
  return { answers, sell_now: board.sell_now.filter(slug => answers[slug]), wait: board.wait.filter(slug => answers[slug]) };
}

export interface AnswerText { act: 'sell' | 'wait' | null; head: string; why: string }

/** The app's answer in a sentence. The order comes from the snapshot; this
 *  only words it. */
export function answerText(answer: BoardAnswer | undefined, row: DeskRow): AnswerText {
  if (answer?.act) return { act: answer.act === 'sell_now' ? 'sell' : 'wait', head: answer.act === 'sell_now' ? 'Sell now.' : 'Better to wait.', why: reason(answer, row) };
  if (answer) return { act: null, head: 'No strong call.', why: answer.basis === 'calendar' ? reason(answer, row) : 'Its price is falling while far more are sold than usual, and fewer than half of drops like this were followed by a higher price within a month.' };
  if (row.price == null) return { act: null, head: 'No price yet.', why: 'Nobody has traded or listed it recently.' };
  return { act: null, head: 'No strong call.', why: !(row.vol > 0) ? 'Nobody has traded it in the last 48 hours.' : 'Nothing marks today as a good or a bad day to sell it.' };
}

const days = (n: number): string => n === 1 ? '1 day' : `${n} days`;

function reason({ act, cause }: BoardAnswer, row: DeskRow): string {
  const day = (iso: string) => { const ms = Date.parse(`${iso}T00:00:00Z`); return Number.isFinite(ms) ? utcDay(ms, true) : iso; };
  switch (cause?.kind) {
    case 'released': return `It came out ${days(cause.days)} ago, and new Primes usually get cheaper over their first weeks.`;
    case 'unvaulted': return `It returned to the drop tables for good ${days(cause.days)} ago, so supply keeps growing.`;
    case 'reprint': return `Prime Resurgence sells it until ${day(cause.until)}, and prices usually slip while it does.`;
    case 'relic_reprint': return `Prime Resurgence relics drop it until ${day(cause.until)}, which adds supply.`;
    case 'post_vault': return `It was vaulted ${days(cause.days)} ago, and prices usually climb for months after that.`;
    case 'year_high': return `It is at ${cause.pct}% of its highest price in a year.`;
    case 'vault_soon': return `It may be vaulted in about ${days(cause.days)}, and prices usually climb after that.`;
    default: return act === 'sell_now' ? 'It is near its highest price in 90 days.'
      : (row.median90 ?? 0) >= DEAR_PLAT ? 'It is near its lowest price in 90 days. At around 100p and over, dips like this were followed by a lower price almost as often as a higher one, so waiting is close to a coin flip.'
      : 'It is near its lowest price in 90 days. About half of dips like this were followed by a higher price within a month, and about 1 in 6 by a lower one.';
  }
}

export const money = (n: number | null): string => n == null ? '-' : `${plat(n)}p`;
