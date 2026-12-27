// An event's title, short label and description, in the reader's language.
import type { CalendarEvent, CalendarText } from '../../domain/calendar-events';
import type { MessageKey } from '../../i18n/en';
import { t } from '../../i18n/i18n.svelte';
import { listNames } from '../../ui/format';

type Cadence = Extract<CalendarText, { kind: 'routine' }>['cadence'];
const RESET = {
  daily: 'cal.routine.daily', weekly: 'cal.routine.weekly', monthly: 'cal.routine.monthly',
} as const satisfies Record<Cadence, MessageKey>;

const OFFICIAL = ['update', 'devstream', 'prime-access', 'drops', 'nightwave', 'ducats', 'event', 'other'] as const;

export interface EventWords { title: string; short: string; detail: string }

export function eventWords(text: CalendarText): EventWords {
  switch (text.kind) {
    case 'baro': {
      const where = text.where ?? t('cal.baro.relay');
      return { title: t('cal.baro.title', { where }), short: t('cal.baro.short', { where }), detail: t('cal.baro.detail') };
    }
    case 'baro-estimate':
      return { title: t('cal.baroEst.title'), short: t('cal.baroEst.short'), detail: t('cal.baroEst.detail') };
    case 'resurgence': {
      if (!text.names.length) return { title: t('feed.vault'), short: t('feed.vault'), detail: '' };
      const names = listNames(text.names);
      const sold = text.others ? listNames([...text.names, t('cal.resurgence.more', { count: text.others })]) : names;
      return { title: t('cal.resurgence.title', { names: sold }), short: t('cal.resurgence.short', { names }), detail: t('cal.resurgence.detail', { names }) };
    }
    case 'vault': {
      const names = listNames(text.names);
      return { title: t('cal.vault.title', { names }), short: t('cal.vault.short', { names }), detail: t('cal.vault.detail') };
    }
    case 'deal':
      return {
        title: text.discount !== null && text.price !== null
          ? t('cal.deal.titlePriced', { item: text.item, discount: text.discount, price: text.price })
          : t('cal.deal.title', { item: text.item }),
        short: t('cal.deal.short', { item: text.item }),
        detail: t('cal.deal.detail'),
      };
    case 'event': {
      const rewards = listNames(text.rewards.slice(0, 3));
      const detail = !text.rewards.length ? t('cal.event.detail') : t(text.rewards.length > 3 ? 'cal.event.rewardsMore' : 'cal.event.rewards', { rewards });
      const title = text.title ?? t('cal.event.untitled');
      return { title, short: title, detail };
    }
    case 'alert': {
      const rewards = text.rewards.length
        ? listNames(text.rewards.map(({ item, count }) => (count > 1 ? t('cal.alert.count', { item, count }) : item)))
        : t('cal.alert.credits', { credits: text.credits ?? 0 });
      return {
        title: t('cal.alert.title', { rewards }),
        short: t('cal.alert.short', { rewards }),
        detail: text.rewards.length && text.credits ? t('cal.alert.detailCredits', { credits: text.credits }) : t('cal.alert.detail'),
      };
    }
    case 'booster': {
      const boost = t(`cal.boost.${text.boost}`);
      const title = text.factor === null ? boost : t('cal.booster.title', { boost, factor: text.factor });
      return { title, short: title, detail: t('cal.booster.detail') };
    }
    case 'nightwave':
      return {
        title: t(text.intermission ? 'cal.nightwave.intermission' : 'cal.nightwave.season'),
        short: t('cal.nightwave.short'),
        detail: t('cal.nightwave.detail'),
      };
    case 'official': {
      const type = (OFFICIAL as readonly string[]).includes(text.type) ? (text.type as (typeof OFFICIAL)[number]) : 'other';
      return { title: text.title, short: text.title, detail: text.note ?? t(`cal.official.${type}`) };
    }
    case 'given':
      return { title: text.title, short: text.title, detail: text.detail };
    case 'routine': {
      const reset = t(RESET[text.cadence]);
      const shown = text.open.slice(0, 3);
      const tasks = text.open.length > 3
        ? t('cal.routine.openMore', { tasks: shown.join(', '), more: text.open.length - 3 })
        : t('cal.routine.openList', { tasks: listNames(shown) });
      return {
        title: t('cal.routine.title', { reset, open: text.open.length, total: text.total }),
        short: t('cal.routine.short', { reset, open: text.open.length }),
        detail: tasks,
      };
    }
  }
}

export const wordsOf = (event: CalendarEvent): EventWords => eventWords(event.text);

/** What the source says an event brings: Baro's stock, a rotation's packs, an
 *  event's rewards and how much of them could be read. */
export function factsOf({ text }: CalendarEvent): string | null {
  switch (text.kind) {
    case 'baro': return text.stock ? t('feed.baroStock', { count: text.stock }) : t('feed.baroNoStock');
    case 'resurgence': return text.packs === null ? null : t('feed.packs', { count: text.packs });
    case 'event': {
      if (text.coverage === 'unknown') return t('feed.rewardsUnknown');
      const parts: string[] = [];
      if (text.count > 0) parts.push(t('feed.rewards', { count: text.count }));
      if (text.credits > 0) parts.push(t('feed.credits', { credits: text.credits }));
      if (text.coverage === 'partial') parts.push(t('feed.partial'));
      return parts.join(' · ') || null;
    }
    default: return null;
  }
}

/** Why a tile's reward list cannot be relied on in full, or null when it can. */
export function caveatsOf({ text, stale }: CalendarEvent): { partial: string | null; stale: string | null } {
  const coverage = text.kind === 'event' ? text.coverage : 'complete';
  return {
    partial: coverage === 'partial' ? t('feed.partial') : coverage === 'unknown' ? t('feed.rewardsUnknown') : null,
    stale: !stale ? null : stale.days === null ? t('feed.ageUnknown') : t('feed.ageDays', { n: stale.days }),
  };
}

const UNKNOWN_BECAUSE: Partial<Record<CalendarEvent['kind'], MessageKey>> = {
  baro: 'cal.unknown.baro', resurgence: 'cal.unknown.resurgence', event: 'feed.reachRewards',
};

/** Why it cannot be said in full what an event touches: its list is not out or
 *  not known, or something on it is not an item the app could identify. */
function unknownBecause({ kind, text }: CalendarEvent): string | null {
  const listed = text.kind === 'baro' ? text.stock > 0 : text.kind === 'resurgence' && text.packs !== null;
  const because = listed ? 'cal.unknown.unmatched' : UNKNOWN_BECAUSE[kind];
  return because ? t(because) : null;
}

/** What an event touches in the inventory, in a tile's few words and in full.
 *  "Nothing you hold" is said only in full, and only when it is known. */
export function reachWords(event: CalendarEvent): { held: boolean; short: string | null; full: string; why: string | null } | null {
  const count = event.affects?.length ?? 0;
  const why = unknownBecause(event);
  const relics = event.unidentified_relics;
  switch (event.reach) {
    case 'hits': return { held: true, short: t('cal.youHold', { count }), full: t('cal.youHoldStop', { count }), why: relics ? t('cal.leavesOutRelics', { count: relics }) : null };
    case 'partial-hits': return { held: true, short: t('feed.atLeast', { count }), full: t('feed.atLeast', { count }), why };
    case 'none': return { held: false, short: null, full: relics ? t('cal.noneHeldButRelics', { count: relics }) : t('cal.noneHeld'), why: null };
    case 'scan': return { held: false, short: t('feed.scan'), full: t('feed.reachInventory'), why: null };
    case 'unknown': return { held: false, short: t('feed.reachUnknown'), full: t('feed.reachUnknown'), why };
    default: return null;
  }
}
