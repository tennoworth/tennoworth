import { native } from './native';

export type WeekendNudge = 'before' | 'during';

const NUDGES = [null, 'before', 'during'] as const;

export function weekendNudge(now: Date): WeekendNudge | null {
  return NUDGES[native().web_weekend_nudge(now.getDay())] ?? null;
}
