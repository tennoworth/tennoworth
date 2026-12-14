import { formatLocale, t } from '../i18n/i18n.svelte';
import { joinNames } from '../domain/calendar-events';
import { native } from '../domain/native';
import type { UsedBy } from '../contracts/generated/domain';

/** What tells two listings of one item apart, as it follows the item's name:
 *  "rank 5 · large". Empty when neither is known. */
export function tierText(rank: number | null | undefined, subtype: string | null | undefined): string {
  return [rank == null ? '' : t('riven.modRank', { rank }), subtype ?? ''].filter(Boolean).join(' · ');
}

export function wfmItemUrl(slug: string): string {
  return `https://warframe.market/items/${slug}`;
}

// warframestat's Baro feed usually carries display names ("Strata Relay
// (Earth)"), but event nodes leak internals - TennoConHUB2 rendered raw in the
// countdown. Map the known offenders, pass everything else through.
const NODE_NAMES: Record<string, string> = {
  TennoConHUB2: 'TennoCon Relay',
  SolarisUnitedHub1: 'Fortuna backroom',
};

export function baroLocation(location: string): string {
  return NODE_NAMES[location] ?? location;
}

/** A duration as "3d 4h" / "4h 12m" / "12m". Null/negative/non-finite render
 *  as an em dash - the Baro feed goes absent during outages, and a countdown
 *  reading "NaNd NaNh" is worse than one that admits it doesn't know. */
export function humanWindow(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms) || ms < 0) return '-';
  const totalMin = Math.floor(ms / 60000);
  const d = Math.floor(totalMin / (60 * 24));
  const h = Math.floor((totalMin / 60) % 24);
  const m = totalMin % 60;
  if (d > 0) return t('format.daysHours', { d, h });
  if (h > 0) return t('format.hoursMinutes', { h, m });
  return t('format.minutes', { m });
}

/** A local date and time as "Oct 28, 12:17 PM", with the year only when it is
 *  not the current one. */
export function shortStamp(at: Date | number | string, now: Date = new Date()): string {
  const d = at instanceof Date ? at : new Date(at);
  if (Number.isNaN(d.getTime())) return '-';
  const sameYear = d.getFullYear() === now.getFullYear();
  return d.toLocaleString(formatLocale(), { month: 'short', day: 'numeric', ...(sameYear ? {} : { year: 'numeric' }), hour: '2-digit', minute: '2-digit' });
}

/** Platinum, rounded and thousands-separated by default; callers add units.
 *  Plat is always a whole number to the user; WFM has no fractional prices. */
export function plat(
  v: number | null | undefined,
  options: { useGrouping?: boolean } = {},
): string {
  if (v == null || !Number.isFinite(v)) return '-';
  return platFormat(options.useGrouping !== false).format(Math.round(v));
}
export function bytes(v: number, perSecond = false): string {
  const units = ['byte', 'kilobyte', 'megabyte', 'gigabyte'] as const;
  let value = Math.max(0, Number.isFinite(v) ? v : 0);
  let i = 0;
  while (value >= 1000 && i < units.length - 1) { value /= 1000; i += 1; }
  return new Intl.NumberFormat(formatLocale(), {
    style: 'unit', unit: perSecond ? `${units[i]}-per-second` : units[i], unitDisplay: 'short',
    maximumFractionDigits: i === 0 || value >= 100 ? 0 : 1,
  }).format(value);
}
const platFormats = new Map<string, Intl.NumberFormat>();
function platFormat(grouping: boolean): Intl.NumberFormat {
  const key = `${formatLocale() ?? ''}|${grouping}`;
  let format = platFormats.get(key);
  if (!format) platFormats.set(key, format = new Intl.NumberFormat(formatLocale(), { useGrouping: grouping }));
  return format;
}

/** Split the copies a row holds back into "leveled" (untradeable in-game) and
 *  "kept" (the user's Keep-copies reserve). Leveled is clamped to heldBack:
 *  with a reserve of 0 a row can hold back fewer copies than it has leveled. */
export function ownedBreakdown(
  owned: number,
  sellable: number,
  leveled: number | null | undefined,
): { heldBack: number; leveledPart: number; keptPart: number } {
  const heldBack = owned - sellable;
  const leveledPart = Math.min(leveled || 0, heldBack);
  return { heldBack, leveledPart, keptPart: heldBack - leveledPart };
}

export function leveledNoteTitle(): string {
  return t('format.leveledNote');
}

export function keptNoteTitle(keptPart: number): string {
  return t('format.keptNote', { count: keptPart });
}

/** Every loadout that equips a ranked row's copies, as the player knows it:
 *  the frame or weapon's name, or the operator, drifter or another loadout
 *  for one no item carries. */
export function loadoutNames(usedBy: UsedBy | null | undefined): string[] {
  const label = (list: string) =>
    list === 'OperatorLoadOuts' ? t('format.loadout.operator')
      : list === 'AdultOperatorLoadOuts' ? t('format.loadout.drifter')
        : t('format.loadout.other');
  return [...new Set((usedBy?.loadouts ?? []).map(l => l.name ?? label(l.list)))];
}

export function inUseNoteTitle(inUse: number, usedBy?: UsedBy | null): string {
  const names = loadoutNames(usedBy);
  const unplaced = usedBy?.unplaced ?? 0;
  if (!usedBy || (!names.length && !unplaced)) return t('format.inUseNote', { count: inUse });
  return [
    names.length ? t('format.inUseOn', { count: inUse - unplaced, names: listNames(names) }) : '',
    unplaced ? t('format.unplacedNote', { count: unplaced }) : '',
  ].filter(Boolean).join(' ');
}

export function listNames(names: string[]): string {
  const locale = formatLocale();
  return locale ? new Intl.ListFormat(locale, { type: 'conjunction' }).format(names) : joinNames(names);
}


/** "3d 12h" - foundry time in the units the game shows. */
export function humanBuildTime(seconds: number): string {
  if (seconds <= 0) return t('format.instant');
  const hours = Math.round(seconds / 3600);
  const days = Math.floor(hours / 24);
  const rem = hours % 24;
  if (days > 0) return rem > 0 ? t('format.daysHours', { d: days, h: rem }) : t('format.days', { d: days });
  return t('format.hours', { h: hours });
}

/** Relative age that already reads as a time phrase ("3 d ago", "just now"),
 *  so callers write "updated {age}", never "{age} old". */
export function ago(ts: string | number | null | undefined, now: number): string | null {
  if (!ts) return null;
  const timestamp = new Date(ts).getTime();
  if (!Number.isFinite(timestamp)) return null;
  // A skewed producer clock can stamp `updated_at` in the future.
  const minutes = Math.max(0, Math.round((now - timestamp) / 60000));
  if (minutes < 1) return t('format.justNow');
  if (minutes < 60) return t('format.minutesAgo', { n: minutes });
  if (minutes < 60 * 24) return t('format.hoursAgo', { n: Math.round(minutes / 60) });
  return t('format.daysAgo', { n: Math.round(minutes / 1440) });
}

export type Freshness = 'unknown' | 'fresh' | 'aging' | 'stale';
const FRESHNESS: readonly Freshness[] = ['fresh', 'aging', 'stale'];

function freshness(clock: 0 | 1, stamp: string | number | null | undefined, now: number): Freshness {
  if (!stamp) return 'unknown';
  return FRESHNESS[native().web_freshness(clock, new Date(stamp).getTime(), now)] ?? 'stale';
}

export function marketFreshness(updatedAt: string | number | null | undefined, now: number): Freshness {
  return freshness(0, updatedAt, now);
}

export function inventoryFreshness(lastUpdated: number | null | undefined, now: number): Freshness {
  return freshness(1, lastUpdated, now);
}

export function notificationDate(seconds: number, now: number) {
  const date = new Date(seconds * 1000);
  if (!Number.isFinite(date.getTime())) {
    return { key: 'unknown', label: t('format.unknownDate'), date: '', shortDate: '', time: t('format.unknownTime'), iso: undefined };
  }
  const key = (d: Date) => `${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
  const today = new Date(now);
  const yesterday = new Date(now);
  yesterday.setDate(yesterday.getDate() - 1);
  return {
    key: key(date),
    label: key(date) === key(today) ? t('format.today') : key(date) === key(yesterday) ? t('format.yesterday') : date.toLocaleDateString(formatLocale(), { weekday: 'long' }),
    date: date.toLocaleDateString(formatLocale(), { year: 'numeric', month: 'long', day: 'numeric' }),
    shortDate: date.toLocaleDateString(formatLocale(), { month: 'short', day: 'numeric' }),
    time: date.toLocaleTimeString(formatLocale(), { hour: 'numeric', minute: '2-digit', second: '2-digit' }),
    iso: date.toISOString(),
  };
}
