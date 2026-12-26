import type { SettingsStore } from '../../contracts/state-store';
import type { EventKind } from '../../domain/calendar-events';
import { hiddenByDefault, KINDS } from './kinds';

export type CalendarViewId = 'board' | 'month' | 'lanes';
export const VIEWS: CalendarViewId[] = ['board', 'month', 'lanes'];
export const SAVED_VERSION = 2;

/** The view and the hidden kinds the reader last chose on this device. */
export function savedCalendar(store: SettingsStore | undefined, surface: 'desktop' | 'hosted'): { view: CalendarViewId; hidden: EventKind[] } {
  try {
    const value = JSON.parse(store?.getSetting('calendar') ?? 'null');
    const view = VIEWS.includes(value?.view as CalendarViewId) ? value.view as CalendarViewId : 'board';
    const hidden: EventKind[] = Array.isArray(value?.hidden) ? value.hidden.filter((k: unknown): k is EventKind => KINDS.includes(k as EventKind)) : hiddenByDefault(surface);
    // The desktop hid Darvo by default while Baro and Routines listed him, so
    // a choice saved then holds the default, not the player's wish.
    if (surface === 'desktop' && value?.version !== SAVED_VERSION) return { view, hidden: hidden.filter(k => k !== 'deal') };
    return { view, hidden };
  } catch { return { view: 'board', hidden: hiddenByDefault(surface) }; }
}
