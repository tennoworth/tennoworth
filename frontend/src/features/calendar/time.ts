// Event times are shown in UTC, as DE announces them, with the reader's own
// time beside it where a single moment matters.
import { eventKey, type CalendarEvent } from '../../domain/calendar-events';
import { formatLocale, t } from '../../i18n/i18n.svelte';

export const DAY = 86_400_000;

export function utcDay(ms: number, long = false): string {
  return new Date(ms).toLocaleDateString(formatLocale() ?? 'en-GB', long
    ? { weekday: 'long', day: 'numeric', month: 'long', timeZone: 'UTC' }
    : { weekday: 'short', day: 'numeric', month: 'short', timeZone: 'UTC' });
}

export function utcTime(ms: number): string {
  return new Date(ms).toLocaleTimeString(formatLocale() ?? 'en-GB', { hour: '2-digit', minute: '2-digit', timeZone: 'UTC' });
}

export function localTime(ms: number): string {
  return new Date(ms).toLocaleString(formatLocale(), { weekday: 'short', hour: '2-digit', minute: '2-digit' });
}

export function dayStart(ms: number): number {
  const d = new Date(ms);
  return Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate());
}

/** Monday 00:00 UTC of the week containing `ms`. */
export function weekStart(ms: number): number {
  const day = dayStart(ms);
  return day - ((new Date(day).getUTCDay() + 6) % 7) * DAY;
}

export function countdown(ms: number): string {
  const days = Math.floor(ms / DAY);
  const hours = Math.floor((ms % DAY) / 3_600_000);
  if (days > 0) return t('cal.days', { d: String(days), h: String(hours).padStart(2, '0') });
  return t('cal.hours', { h: String(hours), m: String(Math.floor((ms % 3_600_000) / 60_000)).padStart(2, '0') });
}

/** One part of a UTC date, for date tiles: splitting a formatted date breaks in other languages. */
export function utcPart(ms: number, part: 'month' | 'weekday'): string {
  return new Date(ms).toLocaleDateString(formatLocale() ?? 'en-GB', { [part]: 'short', timeZone: 'UTC' });
}

/** "in 3d", "18h left": how long until an event starts, or ends once under
 *  way. An estimated date gets none, since it would read as a promise. */
export function remaining(event: CalendarEvent, now: number): string | null {
  if (event.estimate) return null;
  const starts = event.from > now;
  if (!starts && event.to === null) return null;
  const ms = eventKey(event, now) - now;
  if (ms < 3_600_000) return ms > 0 ? countdown(ms) : null;
  // Rounded down like the countdown, so a deadline never looks further off.
  const hours = Math.floor(ms / 3_600_000);
  const days = Math.floor(hours / 24);
  if (starts) return hours >= 24 ? t('feed.inDays', { n: days }) : t('feed.inHours', { n: hours });
  return hours >= 24 ? t('feed.daysLeft', { n: days }) : t('feed.hoursLeft', { n: hours });
}
