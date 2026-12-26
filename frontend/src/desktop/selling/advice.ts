import type { SellRow } from '../../contracts/selling';
import type { MarketItemEntry } from '../../contracts/data';
import type { Cause, Verdict as CalendarVerdict } from '../../contracts/generated/domain';
import type { RowAdvice as NativeAdvice } from '../../contracts/generated/web';
import { resolveMarketTiers, scoringEntry } from '../../domain/market';
import { call } from '../../domain/native';
import { formatLocale, t } from '../../i18n/i18n.svelte';

export type Verdict = 'sell' | 'wait';
/** Everything the Advice cell can say: a verdict, or a note without one. */
export type Answer = Verdict | 'falling' | 'reprint';
export const ANSWERS: readonly Answer[] = ['sell', 'wait', 'falling', 'reprint'];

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

/** The word for an answer without a verdict, where its reason does not fit. */
export const NOTE_LABEL = { falling: 'table.pill.drop', reprint: 'table.note.reprint' } as const;

/** Why these two are not a verdict, said in the filter's list. */
export const NOTE_HINT = { falling: 'table.advice.fallingHint', reprint: 'table.advice.reprintHint' } as const;

export const ANSWER_LABEL = { sell: 'table.verdict.sell', wait: 'table.verdict.wait', ...NOTE_LABEL } as const;

type Placed = Partial<Pick<SellRow, 'in_sets' | 'sellable'>>;

/** Every copy goes into a set that sells better whole, so there is nothing to
 *  sell or wait on: the row says "in set" instead of an answer. */
export const usedUpInSets = (r: Placed): boolean => !!r.in_sets && r.sellable === 0;

/** Which answer a row gives; the Advice filter keeps rows by it. */
export function answerOf(r: Pick<SellRow, 'row_advice'> & Placed): Answer | null {
  const a: NativeAdvice | null | undefined = r.row_advice;
  if (!a || usedUpInSets(r)) return null;
  if (a.act) return a.act === 'sell_now' ? 'sell' : 'wait';
  return a.basis === 'calendar' ? 'reprint' : 'falling';
}

const PRICE_WHY = { sell_now: 'peak', wait: 'hold', none: 'drop' } as const;
const TIMING_WHY = { peak: 'table.why.peak', hold: 'table.why.hold', drop: 'table.why.drop' } as const;
const TIMING_TITLE = { peak: 'table.badge.peak', hold: 'table.badge.hold', drop: 'table.badge.drop' } as const;

/** The usual price from which a dip was followed by a lower price almost as
 *  often as a higher one, so its tooltip quotes no odds (timing.json). */
const DEAR_PLAT = 100;

/** A short calendar date in the reader's locale; the snapshot's ISO date is
 *  shown as is when it does not parse. */
export function causeDay(iso: string): string {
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
    case 'reprint': return t('table.cause.reprint', { date: causeDay(cause.until) });
    case 'relic_reprint': return t('table.cause.relicReprint', { date: causeDay(cause.until) });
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

export function rowAdvice(r: Pick<SellRow, 'row_advice' | 'advice_cause' | 'advice_reasons'> & Placed & Partial<Pick<SellRow, 'median_90d'>>): RowAdvice | null {
  const a: NativeAdvice | null | undefined = r.row_advice;
  const answer = answerOf(r);
  if (!a || !answer) return null;
  const verdict: Verdict | null = answer === 'sell' || answer === 'wait' ? answer : null;
  const note: RowAdvice['note'] = answer === 'falling' || answer === 'reprint' ? answer : null;
  const overruled = a.overruled ? t('table.overruled.sell') : null;
  let why: string;
  let detail: string;
  if (a.basis === 'calendar') {
    const reasons = r.advice_reasons ?? [];
    why = causeText(r.advice_cause) ?? englishCause(reasons);
    detail = reasons.join(' · ') || why;
  } else {
    const timing = PRICE_WHY[a.act ?? 'none'];
    why = t(TIMING_WHY[timing]);
    detail = t(timing === 'hold' && (r.median_90d ?? 0) >= DEAR_PLAT ? 'table.badge.holdDear' : TIMING_TITLE[timing]);
  }
  return { verdict, note, why, title: overruled ? `${detail} · ${overruled}` : detail, overruled };
}

/** A set's answer as Set picks words it. */
export function setAdvice(verdict: CalendarVerdict | undefined, entry: MarketItemEntry | null | undefined): RowAdvice | null {
  return rowAdvice({ row_advice: setAnswer(verdict, entry), advice_cause: verdict?.cause, advice_reasons: verdict?.reasons, median_90d: entry?.median_90d ?? null });
}

/** A set's one answer, the one its Sell row gives (sell_filter::set_advice):
 *  the calendar's verdict and the set's own price position, read from its
 *  snapshot entry as the scorer reads it. Set picks words it; Trade Session
 *  holds a Wait back. */
export function setAnswer(verdict: CalendarVerdict | undefined, entry: MarketItemEntry | null | undefined): NativeAdvice | null {
  const [tier] = entry ? resolveMarketTiers([{ mode: 'row', item: entry, bulk: false, apply_variant: false }]) : [];
  const priced = tier?.entry as MarketItemEntry | null | undefined;
  return call({ op: 'set_advice', input: { verdict: verdict ?? null, market: priced ? scoringEntry(priced) : null } });
}
