import type { SellRow } from '../../contracts/selling';
import type { Cause, Timing, Verdict as CalendarVerdict } from '../../contracts/generated/domain';
import type { RowAdvice as NativeAdvice } from '../../contracts/generated/web';
import { call } from '../../domain/native';
import { formatLocale, t } from '../../i18n/i18n.svelte';

export type Verdict = 'sell' | 'wait';

/** A row's one answer, as the Advice cell words it. Native decides it
 *  (sell_filter::row_advice); this only turns it into text. */
export interface RowAdvice {
  verdict: Verdict | null;
  /** The word a cell too narrow for the reason shows when there is no verdict. */
  note: 'falling' | 'reprint' | null;
  /** The short reason under the verdict. */
  why: string;
  /** The full detail, for the tooltip. */
  title: string;
  /** The muted line saying the price alone would sell now. */
  overruled: string | null;
}

const PRICE_WHY = { sell_now: 'peak', wait: 'hold', none: 'drop' } as const;
const TIMING_WHY = { peak: 'table.why.peak', hold: 'table.why.hold', drop: 'table.why.drop' } as const;
const TIMING_TITLE = { peak: 'table.badge.peak', hold: 'table.badge.hold', drop: 'table.badge.drop' } as const;

/** A short calendar date in the reader's locale; the snapshot's ISO date is
 *  shown as is when it does not parse. */
function day(iso: string): string {
  const ms = Date.parse(`${iso}T00:00:00Z`);
  return Number.isFinite(ms) ? new Date(ms).toLocaleDateString(formatLocale(), { month: 'short', day: 'numeric', timeZone: 'UTC' }) : iso;
}

/** The calendar's cause in the reader's language. Null for a cause the cell
 *  never shows alone (nothing on the calendar), which falls back to the
 *  advisor's English. */
export function causeText(cause: Cause | null | undefined): string | null {
  switch (cause?.kind) {
    case 'released': return t('table.cause.released', { days: cause.days });
    case 'unvaulted': return t('table.cause.unvaulted', { days: cause.days });
    case 'reprint': return t('table.cause.reprint', { date: day(cause.until) });
    case 'relic_reprint': return t('table.cause.relicReprint', { date: day(cause.until) });
    case 'post_vault': return t('table.cause.postVault', { days: cause.days });
    case 'year_high': return t('table.cause.yearHigh', { pct: cause.pct });
    case 'vault_soon': return t('table.cause.vaultSoon', { days: cause.days });
    default: return null;
  }
}

/** The advisor's first reason is written as the cause, " - ", then the
 *  explanation; without a translated cause the line keeps the cause. */
function englishCause(reasons: string[]): string {
  return (reasons[0] ?? '').split(' - ')[0] ?? '';
}

export function rowAdvice(r: Pick<SellRow, 'row_advice' | 'advice_cause' | 'advice_reasons'>): RowAdvice | null {
  const a: NativeAdvice | null | undefined = r.row_advice;
  if (!a) return null;
  const verdict: Verdict | null = a.act === 'sell_now' ? 'sell' : a.act === 'wait' ? 'wait' : null;
  const overruled = a.overruled ? t('table.overruled.sell') : null;
  let why: string;
  let detail: string;
  let note: RowAdvice['note'] = null;
  if (a.basis === 'calendar') {
    const reasons = r.advice_reasons ?? [];
    why = causeText(r.advice_cause) ?? englishCause(reasons);
    detail = reasons.join(' · ') || why;
    if (!verdict) note = 'reprint';
  } else {
    const timing = PRICE_WHY[a.act ?? 'none'];
    why = t(TIMING_WHY[timing]);
    detail = t(TIMING_TITLE[timing]);
    if (!verdict) note = 'falling';
  }
  return { verdict, note, why, title: overruled ? `${detail} · ${overruled}` : detail, overruled };
}

/** The answer for a set Set picks suggests: the calendar's verdict through
 *  the Sell table's rule, with no price position, since a set to build is
 *  not a scored row. */
export function setAdvice(verdict: CalendarVerdict | undefined): RowAdvice | null {
  if (!verdict) return null;
  return rowAdvice({ row_advice: setAnswer(verdict), advice_cause: verdict.cause, advice_reasons: verdict.reasons });
}

/** The native answer for a set: Set picks words it, Trade Session holds a
 *  Wait back. A set built from parts has no price position; one Sell scored
 *  as its own row passes that row's timing, so the hold matches Sell's. */
export function setAnswer(verdict: CalendarVerdict | undefined, timing: Timing = 'neutral'): NativeAdvice | null {
  if (!verdict && timing === 'neutral') return null;
  return call({ op: 'row_advice', input: { verdict: verdict ?? null, timing } });
}
