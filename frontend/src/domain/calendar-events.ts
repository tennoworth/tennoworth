// Every dated thing the Calendar shows, from data the app already has.
//
// Confirmed dates come from DE's worldState (through market.json) and from the
// curated announcement feed. Estimates (Baro's later visits, Prime vaulting)
// are projections and say so: they carry `estimate` and never advice, because
// presenting a guess as a date is how a calendar loses trust. The rows come
// from the native rule (market_domain::calendar::events); this file names the
// sets they carry and orders them, and the routine rows (desktop only) join
// them here.

import type { Market, OwnedRecord } from '../contracts/data';
import type { AnnouncementFeed } from '../contracts/generated/desktop';
import type { CalendarHolding, DatedEvent, DatedSource, DatedText } from '../contracts/generated/web';
import { unrankedOwned } from './market';
import { call } from './native';

export type EventKind = DatedEvent['kind'] | 'routine';

export interface CalendarEvent {
  /** Stable across refreshes of the same snapshot, so a selection survives. */
  id: string;
  kind: EventKind;
  /** Epoch ms. */
  from: number;
  /** Epoch ms; `null` for a single moment such as a deadline. */
  to: number | null;
  /** What to say about it; the view words it (features/calendar/wording.ts). */
  text: CalendarText;
  estimate: boolean;
  /** Who published the date. */
  source: DatedSource | 'routine';
  sourceUrl?: string;
  /** Owned slugs this event touches; absent when that cannot be known. */
  affects?: string[];
  /** Whether `affects` can be trusted to be all of it. */
  reach?: DatedEvent['reach'];
  /** Relics on sale that matched no market item, when they are all `reach` leaves out. */
  unidentified_relics?: DatedEvent['unidentified_relics'];
  /** Set when the reward list was last read too long ago to rely on. */
  stale?: DatedEvent['stale'];
}

/**
 * The facts behind an event's title and description. Events DE or our feed
 * name themselves carry that text as published (`given`); the rest are worded
 * by the view, in the reader's language.
 */
export type CalendarText =
  | Exclude<DatedText, { kind: 'resurgence' | 'vault' }>
  /** Its Warframes by name, and how many more sets it is known to sell. */
  | { kind: 'resurgence'; names: string[]; others: number; packs: number | null }
  | { kind: 'vault'; names: string[] }
  /** A routine list's next reset and what is still open on it (desktop only). */
  | { kind: 'routine'; cadence: 'daily' | 'weekly' | 'monthly'; open: string[]; total: number };

export function primeName(market: Market | null | undefined, slug: string): string {
  return market?.calendar?.primes?.[slug]?.name
    ?? slug.replace(/_set$/, '').split('_').map(word => word.charAt(0).toUpperCase() + word.slice(1)).join(' ');
}

export function joinNames(names: string[]): string {
  return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0] ?? '';
}

function named(market: Market | null | undefined, text: DatedText): CalendarText {
  if (text.kind === 'resurgence') return { kind: 'resurgence', names: text.sets.map(slug => primeName(market, slug)), others: text.others, packs: text.packs };
  if (text.kind === 'vault') return { kind: 'vault', names: text.sets.map(slug => primeName(market, slug)).sort() };
  return text;
}

/** The snapshot surfaces the calendar rule reads; the rest stays on the page. */
function calendarMarket(market: Market | null | undefined): Pick<Market, 'baro' | 'calendar' | 'set_to_parts' | 'de' | 'event_rewards' | 'surface_provenance'> | null {
  if (!market) return null;
  const { baro, calendar, set_to_parts, de, event_rewards, surface_provenance } = market;
  return { baro, calendar, set_to_parts, de, event_rewards, surface_provenance };
}

/** Absent until an inventory loads. The app holds an empty list until then, and
 *  a scan that finds nothing tradeable is never kept, so empty is unknown. */
function holdings(owned: Map<string, OwnedRecord> | null | undefined): CalendarHolding[] | null {
  return owned?.size ? [...unrankedOwned(owned).values()].map(({ slug, count }) => ({ slug, count })) : null;
}

export function calendarEvents(
  market: Market | null | undefined,
  feed: AnnouncementFeed | null | undefined,
  now: number,
  owned?: Map<string, OwnedRecord> | null,
): CalendarEvent[] {
  const events = call({ op: 'calendar_events', input: { market: calendarMarket(market), feed: feed ?? null, owned: holdings(owned), now } });
  return events
    .map(({ text, ...event }): CalendarEvent => ({ ...event, text: named(market, text) }))
    .sort((a, b) => a.from - b.from || a.id.localeCompare(b.id));
}

/** How many confirmed dates still ahead or under way are known to touch what the
 *  player holds. One whose reach is unknown is left out rather than guessed, and
 *  so is Baro's visit beside a page that already shows it. */
export function affectingCount(market: Market | null | undefined, owned: Map<string, OwnedRecord>, now: number, hidden: readonly EventKind[], besideBaro = false): number {
  return calendarEvents(market, null, now, owned)
    .filter(event => !event.estimate && !hidden.includes(event.kind) && !(besideBaro && event.kind === 'baro') && eventEnd(event) >= now && (event.affects?.length ?? 0) > 0).length;
}

/** The moment an event matters most from `now`: its start, or its end once under way. */
export function eventKey(event: CalendarEvent, now: number): number {
  return event.from <= now && event.to !== null ? event.to : event.from;
}

export function eventEnd(event: CalendarEvent): number {
  return event.to ?? event.from;
}
