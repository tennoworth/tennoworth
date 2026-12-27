import type { MarketItemEntry } from '../contracts/data';
import { native } from './native';

type Book = Pick<MarketItemEntry, 'low5_avg' | 'low20_avg' | 'sells'>;

const num = (v: unknown) => Number(v) || 0;

/** The lot total that matches the lowest ask, when `price` for a lot of
 *  `perTrade` stands above it in a book of 20 or more near-equal sellers;
 *  null when the price needs no such line (market_domain::listing::crowd_ask). */
export function crowdAsk(price: number, perTrade: number | null | undefined, ask: number | null | undefined, book: Book | null | undefined): number | null {
  const match = native().web_crowd_ask(num(price), perTrade ?? 1, num(ask), num(book?.low5_avg), num(book?.low20_avg), num(book?.sells));
  return Number.isNaN(match) ? null : match;
}
