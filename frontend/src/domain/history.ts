// Year-long daily price history: the `history.json` the box builds from relics.run.

import type { YearView } from '../contracts/generated/web';
import { call } from './native';
import { RFC3339 } from './market';

export interface HistorySeries {
  /** Daily median on the item's tracked tier; null = no closed trades (or the
   *  day's source file was unavailable - see History.missing_days). */
  median: Array<number | null>;
  volume: number[];
  subtype?: string | null;
}

export interface History {
  generated_at: string;
  start: string;
  days: number;
  /** ISO date of the last day with data (relics.run publishes with lag). */
  through?: string | null;
  items: Record<string, HistorySeries>;
  missing_days?: string[];
}

const DAY_MS = 86_400_000;
/** UTC midnight of a real `YYYY-MM-DD` date; null otherwise, including overflow like 2025-02-31 that `Date.parse` rolls forward. */
export function isoDayMs(day: unknown): number | null {
  if (typeof day !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(day)) return null;
  const ms = Date.parse(day + 'T00:00:00Z');
  return Number.isFinite(ms) && new Date(ms).toISOString().slice(0, 10) === day ? ms : null;
}
export const isoDay = (ms: number): string => new Date(ms).toISOString().slice(0, 10);

/** The shape check for `history.json`: the window must be a real date range,
 *  `through` must fall inside it, and a gap list must be dates. Cases are in
 *  tests/fixtures/history/cases.json, shared with market_domain::history. */
export function historyProblem(h: unknown): string | null {
  if (!h || typeof h !== 'object' || Array.isArray(h)) return 'document';
  const o = h as Record<string, unknown>;
  const start = isoDayMs(o.start);
  if (start === null) return 'start';
  if (!Number.isInteger(o.days) || (o.days as number) < 1 || (o.days as number) > 4000) return 'days';
  if (typeof o.generated_at !== 'string' || !RFC3339.test(o.generated_at) || !Number.isFinite(Date.parse(o.generated_at))) return 'generated_at';
  if (!o.items || typeof o.items !== 'object' || Array.isArray(o.items)) return 'items';
  if (o.through != null) {
    const through = isoDayMs(o.through);
    if (through === null || through < start || through > start + ((o.days as number) - 1) * DAY_MS) return 'through';
  }
  if (o.missing_days != null && !(Array.isArray(o.missing_days) && o.missing_days.every(day => typeof day === 'string'))) return 'missing_days';
  return null;
}

export function isHistory(h: unknown): h is History {
  return historyProblem(h) === null;
}

/** The last day of the window that holds data: `through` when the producer
 *  recorded one, otherwise the window's nominal end. */
export function historyThrough(h: History): string {
  return h.through ?? isoDay(isoDayMs(h.start)! + (h.days - 1) * DAY_MS);
}

/** For each series: its summary over the whole window (`stats`, null under
 *  `minDays` traded days - a Δ1y from three trades is noise, not signal) and
 *  its daily medians downsampled to `buckets` values for a 1-year sparkline. */
export function yearViews(series: HistorySeries[], { minDays, buckets }: { minDays?: number; buckets?: number } = {}): YearView[] {
  if (series.length === 0) return [];
  return call({ op: 'year_views', input: {
    medians: series.map((s) => s.median.map((m) => typeof m === 'number' ? m : null)),
    ...(minDays === undefined ? {} : { min_days: minDays }),
    ...(buckets === undefined ? {} : { buckets }),
  } });
}
