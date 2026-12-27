import { afterEach, describe, expect, it } from 'vitest';
import { i18n } from '../../i18n/i18n.svelte';
import type { CalendarText } from '../../domain/calendar-events';
import { eventWords, reachWords } from './wording';

afterEach(() => i18n.use('en'));

describe('eventWords', () => {
  it('words Baro, with or without a known relay', () => {
    expect(eventWords({ kind: 'baro', where: 'Pluto Relay', stock: 0 })).toMatchObject({ title: 'Baro Ki’Teer at Pluto Relay', short: 'Baro · Pluto Relay' });
    expect(eventWords({ kind: 'baro', where: null, stock: 0 }).title).toBe('Baro Ki’Teer at a relay');
    expect(eventWords({ kind: 'baro-estimate' }).short).toBe('Baro (est.)');
  });

  it('lists names the way the English calendar always did', () => {
    expect(eventWords({ kind: 'resurgence', names: ['Protea Prime', 'Ivara Prime'], others: 0, packs: null }).title).toBe('Prime Resurgence: Protea Prime and Ivara Prime');
    const sells = eventWords({ kind: 'resurgence', names: ['Protea Prime', 'Ivara Prime'], others: 4, packs: 21 });
    expect(sells).toMatchObject({ title: 'Prime Resurgence: Protea Prime, Ivara Prime and 4 more', short: 'Resurgence · Protea Prime and Ivara Prime' });
    expect(eventWords({ kind: 'resurgence', names: [], others: 4, packs: 4 }).title).toBe('Prime Vault rotation');
    expect(eventWords({ kind: 'vault', names: ['Cedo Prime', 'Lavos Prime'] }).title).toBe('Cedo Prime and Lavos Prime may be vaulted');
  });

  it('names three rewards and says when there are more', () => {
    expect(eventWords({ kind: 'event', title: 'Heat Fissure', rewards: ['Kuva', 'Ayatan Sculpture', 'Riven Mod', 'Forma'], count: 4, credits: 0, coverage: 'complete' }).detail)
      .toBe('In-game event. Rewards include Kuva, Ayatan Sculpture and Riven Mod and more.');
    expect(eventWords({ kind: 'event', title: 'Heat Fissure', rewards: [], count: 4, credits: 0, coverage: 'complete' }).detail).toBe('In-game event.');
  });

  it('names an event DE left unnamed', () => {
    expect(eventWords({ kind: 'event', title: null, rewards: ['Primed Fury'], count: 1, credits: 0, coverage: 'complete' })).toMatchObject({ title: 'In-game event', short: 'In-game event' });
  });

  it('gives each unknown reach its own reason', () => {
    const texts: Record<'baro' | 'resurgence' | 'event', CalendarText> = { baro: { kind: 'baro', where: null, stock: 0 }, resurgence: { kind: 'resurgence', names: [], others: 0, packs: null }, event: { kind: 'event', title: null, rewards: [], count: 0, credits: 0, coverage: 'partial' } };
    const why = (kind: 'baro' | 'resurgence' | 'event', reach: 'unknown' | 'partial-hits' | 'none' = 'unknown', text = {}) =>
      reachWords({ id: 'x', kind, from: 0, to: 1, text: { ...texts[kind], ...text } as CalendarText, estimate: false, source: 'worldstate', reach })?.why;
    expect(why('baro')).toMatch(/item list is not published yet/);
    expect(why('resurgence')).toMatch(/full list of what Varzia sells/);
    expect(why('resurgence', 'partial-hits')).toMatch(/full list of what Varzia sells/);
    expect(why('event')).toMatch(/could not be matched/);
    expect(why('resurgence', 'none')).toBeNull();
    // His list is out, or DE's is known, and something on it is unmatched.
    for (const reach of ['unknown', 'partial-hits'] as const) {
      expect(why('baro', reach, { stock: 39 })).toMatch(/^Some of what is on sale could not be matched/);
      expect(why('resurgence', reach, { packs: 21 })).toMatch(/^Some of what is on sale could not be matched/);
    }
  });

  it('names the relics that could not be identified beside what is known', () => {
    const words = (reach: 'none' | 'hits' | 'scan', unidentified_relics: number) =>
      reachWords({ id: 'x', kind: 'baro', from: 0, to: 1, text: { kind: 'baro', where: null, stock: 39 }, estimate: false, source: 'worldstate', reach, affects: reach === 'hits' ? ['primed_fury'] : [], unidentified_relics });
    expect(words('none', 1)).toMatchObject({ short: null, full: 'Nothing you hold is affected, apart from a relic we could not identify.', why: null });
    expect(words('none', 6)?.full).toBe('Nothing you hold is affected, apart from 6 relics we could not identify.');
    expect(words('hits', 1)).toMatchObject({ short: 'You hold 1 affected item', full: 'You hold 1 affected item.', why: 'That leaves out a relic we could not identify.' });
    expect(words('hits', 6)?.why).toBe('That leaves out 6 relics we could not identify.');
    expect(words('scan', 1)?.why).toBeNull();
  });

  it('words alerts by their rewards, boosters by what they raise, and Nightwave by its phase', () => {
    expect(eventWords({ kind: 'alert', rewards: [{ item: 'Kuva', count: 200000 }, { item: 'Exilus Warframe Adapter', count: 1 }], credits: 10000 }))
      .toEqual({ title: 'Alert: Kuva ×200,000 and Exilus Warframe Adapter', short: 'Alert · Kuva ×200,000 and Exilus Warframe Adapter', detail: 'A mission open for a limited time. Play it before it ends to collect the reward and 10,000 credits.' });
    expect(eventWords({ kind: 'alert', rewards: [], credits: 5000 }).title).toBe('Alert: 5,000 credits');
    expect(eventWords({ kind: 'booster', boost: 'resource-amount', factor: 2 }).title).toBe('Resource drop amount ×2');
    expect(eventWords({ kind: 'booster', boost: 'other', factor: null }).title).toBe('Game-wide booster');
    expect(eventWords({ kind: 'nightwave', intermission: true }).title).toBe('Nightwave intermission');
    expect(eventWords({ kind: 'nightwave', intermission: false }).title).toBe('Nightwave season');
  });

  it('prefers an announcement’s own note, and falls back by its type', () => {
    expect(eventWords({ kind: 'official', title: 'Update 41', note: 'Patch notes follow at release.', type: 'update' }).detail).toBe('Patch notes follow at release.');
    expect(eventWords({ kind: 'official', title: 'Devstream 200', note: null, type: 'devstream' }).detail).toMatch(/^DE presents what is coming next/);
    expect(eventWords({ kind: 'official', title: 'X', note: null, type: 'unheard-of' }).detail).toBe('An announcement from DE.');
  });

  it('shows a Darvo price only when both parts are known', () => {
    expect(eventWords({ kind: 'deal', item: 'Tenno Sword Shield', discount: 90, price: 15 }).title).toBe('Darvo: Tenno Sword Shield (90% off, 15p)');
    expect(eventWords({ kind: 'deal', item: 'Tenno Sword Shield', discount: null, price: null }).title).toBe('Darvo: Tenno Sword Shield');
  });

  it('joins names with the language’s own list', async () => {
    await i18n.use('de');
    expect(eventWords({ kind: 'vault', names: ['Cedo Prime', 'Lavos Prime'] }).short).toContain('Cedo Prime und Lavos Prime');
  });
});
