import { describe, expect, it } from 'vitest';
import type { Market, OwnedRecord } from '../contracts/data';
import { affectingCount, calendarEvents, eventKey } from './calendar-events';
import dates from '../../../tests/fixtures/calendar/date-parse.json';

const NOW = Date.parse('2026-10-13T09:00:00Z');

function market(extra: Partial<Market> = {}): Market {
  return { updated_at: '2026-10-12T23:02:00Z', platform: 'pc', item_count: 0, catalog_count: 0, catalog: {}, items: {}, ...extra };
}
function owned(...slugs: string[]): Map<string, OwnedRecord> {
  return new Map(slugs.map(slug => [slug, { count: 1, name: slug, type: '', slug, subtype: null, kept_lvl: null, leveled: 0 }]));
}
const rotation = { from: '2026-10-01T18:00:00.000Z', to: '2026-10-29T18:00:00.000Z', frames: ['protea_prime_set', 'ivara_prime_set'] };

// The native rules read dates as this engine does; the fixture pins both sides.
it.each(dates.utc as [string, number | null][])('Date.parse(%j) is the fixture value', (raw, ms) => {
  expect(Date.parse(raw)).toBe(ms ?? Number.NaN);
});

describe('calendarEvents', () => {
  it('marks Baro projections as estimates and keeps the confirmed visit', () => {
    const events = calendarEvents(market({ baro: { activation: '2026-10-16T13:00:00Z', expiry: '2026-10-18T13:00:00Z', location: 'Pluto Relay' } }), null, NOW);
    expect(events.map(e => [e.text, e.estimate, new Date(e.from).toISOString()])).toEqual([
      [{ kind: 'baro', where: 'Pluto Relay', stock: 0 }, false, '2026-10-16T13:00:00.000Z'],
      [{ kind: 'baro-estimate' }, true, '2026-10-30T13:00:00.000Z'],
      [{ kind: 'baro-estimate' }, true, '2026-11-13T13:00:00.000Z'],
    ]);
  });

  it('lists a rotation once even when it is both current and in the history', () => {
    const events = calendarEvents(market({ calendar: { resurgence: [rotation], resurgence_current: rotation } }), null, NOW);
    expect(events).toHaveLength(1);
    expect(events[0].text).toEqual({ kind: 'resurgence', names: ['Protea Prime', 'Ivara Prime'], others: 0, packs: null });
    // Under way, so it is filed under the date it ends.
    expect(new Date(eventKey(events[0], NOW)).toISOString()).toBe('2026-10-29T18:00:00.000Z');
  });

  it('knows which held parts a rotation touches, and says nothing without an inventory', () => {
    const data = market({
      calendar: { resurgence_current: rotation },
      set_to_parts: { ivara_prime_set: { name: 'Ivara Prime Set', parts: [{ slug: 'ivara_prime_chassis_blueprint', component_name: 'Chassis' }] } },
    });
    expect(calendarEvents(data, null, NOW, owned('ivara_prime_chassis_blueprint', 'lavos_prime_set'))[0].affects).toEqual(['ivara_prime_chassis_blueprint']);
    expect(calendarEvents(data, null, NOW)[0].affects).toBeUndefined();
    // The app holds an empty list until a scan.
    expect(calendarEvents(data, null, NOW, owned())[0].reach).toBe('scan');
  });

  it('groups estimated vaulting by date and skips confirmed, vaulted, past and distant ones', () => {
    const events = calendarEvents(market({ calendar: { primes: {
      lavos_prime_set: { name: 'Lavos Prime', vaulted: false, est_vault_date: '2026-11-12' },
      cedo_prime_set: { name: 'Cedo Prime', vaulted: false, est_vault_date: '2026-11-12' },
      braton_prime_set: { name: 'Braton Prime', vaulted: false, est_vault_date: '2015-04-13' },
      yareli_prime_set: { name: 'Yareli Prime', vaulted: false, est_vault_date: '2027-02-21' },
      acceltra_prime_set: { name: 'Acceltra Prime', vaulted: true, est_vault_date: '2026-11-01', vault_date: '2026-11-01' },
    } } }), null, NOW);
    expect(events.map(e => [e.text, e.estimate, e.to])).toEqual([[{ kind: 'vault', names: ['Cedo Prime', 'Lavos Prime'] }, true, null]]);
  });

  it('includes curated notices with their source, and drops long-finished events', () => {
    const feed = { version: 1, updated_at: '2026-10-11T19:00:00Z', messages: [
      { id: 'bronco', title: 'Bronco Prime Barrel: 45 → 25 Ducats', body: 'Exchange spare barrels.', source_url: 'https://forums.warframe.com/', starts_at: '2026-10-11T00:00:00Z', ends_at: '2026-10-15T15:00:00Z' },
      { id: 'old', title: 'Old', body: 'Old.', source_url: 'https://forums.warframe.com/', starts_at: '2026-07-01T00:00:00Z', ends_at: '2026-07-02T00:00:00Z' },
    ] };
    const events = calendarEvents(null, feed, NOW);
    expect(events.map(e => [e.id, e.kind, e.sourceUrl])).toEqual([['notice-bronco', 'notice', 'https://forums.warframe.com/']]);
  });

  it('survives missing and malformed surfaces', () => {
    expect(calendarEvents(null, null, NOW)).toEqual([]);
    expect(calendarEvents(market({ baro: { activation: 'soon', expiry: '', location: '' }, calendar: { resurgence_current: { ...rotation, frames: [] } }, de: { deals: [{ item: 'X', expiry: 'never' }] } }), null, NOW)).toEqual([]);
  });

  it('lists named DE events with a few of their rewards and skips unnamed ones', () => {
    const goal = (id: string, title: string, rewards: string[]) => ({ id, source: 'goal' as const, title, starts_at: '2026-10-07T16:00:00Z', ends_at: '2026-10-21T16:00:00Z', completeness: 'complete' as const,
      groups: [{ kind: 'final' as const, rewards: rewards.map(name => ({ unique: `/Lotus/${name}`, name, quantity: 1 })) }] });
    const events = calendarEvents(market({ event_rewards: { goals: { a: goal('a', 'Heat Fissure', ['Kuva', 'Ayatan Sculpture', 'Riven Mod', 'Forma']), b: goal('b', '', ['Kuva']) } } }), null, NOW);
    expect(events.map(e => [e.kind, e.text])).toEqual([['event', { kind: 'event', title: 'Heat Fissure', rewards: ['Kuva', 'Ayatan Sculpture', 'Riven Mod', 'Forma'], count: 4, credits: 0, coverage: 'complete' }]]);
  });

  it('shows curated official dates with their source, as moments when they have no end', () => {
    const feed = { version: 1, updated_at: '2026-10-12T00:00:00Z', messages: [], events: [
      { id: 'devstream-200', kind: 'devstream', title: 'Devstream 200', starts_at: '2026-10-23T19:00:00Z', source_url: 'https://forums.warframe.com/topic/devstream-200/' },
      { id: 'update-41', kind: 'update', title: 'Update 41', starts_at: '2026-11-18T15:00:00Z', ends_at: '2026-11-18T18:00:00Z', source_url: 'https://www.warframe.com/news/update-41', note: 'Patch notes follow at release.' },
      { id: 'old', kind: 'other', title: 'Old', starts_at: '2026-07-01T00:00:00Z', source_url: 'https://www.warframe.com/news' },
    ] };
    const events = calendarEvents(null, feed, NOW);
    expect(events.map(e => [e.id, e.kind, e.to === null, e.source, e.sourceUrl])).toEqual([
      ['official-devstream-200', 'official', true, 'official', 'https://forums.warframe.com/topic/devstream-200/'],
      ['official-update-41', 'official', false, 'official', 'https://www.warframe.com/news/update-41'],
    ]);
    expect(events.map(e => e.text)).toEqual([
      { kind: 'official', title: 'Devstream 200', note: null, type: 'devstream' },
      { kind: 'official', title: 'Update 41', note: 'Patch notes follow at release.', type: 'update' },
    ]);
  });

  it('files alerts and boosters with the in-game events and keeps Nightwave its own kind', () => {
    const events = calendarEvents(market({ de: {
      alerts: [
        { id: 'a1', activation: '2026-10-12T19:00:00Z', expiry: '2026-10-15T19:00:00Z', credits: 10000, rewards: [{ item: 'Kuva', count: 200000 }] },
        { id: 'a2', activation: '2026-10-12T19:00:00Z', expiry: '2026-10-15T19:00:00Z', rewards: [] },
      ],
      boosters: [
        { activation: '2026-10-12T19:00:00Z', expiry: '2026-10-14T19:00:00Z', upgrade: 'GAMEPLAY_PICKUP_AMOUNT', operation: 'MULTIPLY', value: 2 },
        { activation: '2026-10-12T19:00:00Z', expiry: '2026-10-14T19:00:00Z', upgrade: 'GAMEPLAY_SOMETHING_NEW', operation: 'ADD', value: 5 },
      ],
      nightwave: [{ activation: '2026-08-12T15:30:00Z', expiry: '2027-03-08T00:00:00Z', intermission: true }],
    } }), null, NOW);
    expect(events.map(e => [e.id, e.kind, e.text])).toEqual([
      ['nightwave-1786548600000', 'nightwave', { kind: 'nightwave', intermission: true }],
      ['alert-a1', 'event', { kind: 'alert', rewards: [{ item: 'Kuva', count: 200000 }], credits: 10000 }],
      ['booster-1791831600000-GAMEPLAY_PICKUP_AMOUNT', 'event', { kind: 'booster', boost: 'resource-amount', factor: 2 }],
      ['booster-1791831600000-GAMEPLAY_SOMETHING_NEW', 'event', { kind: 'booster', boost: 'other', factor: null }],
    ]);
  });

  it('counts the dates known to touch held items, and nothing it would have to guess', () => {
    const data = market({
      // His stock is not out, so his visit is left out of the count.
      baro: { activation: '2026-10-16T13:00:00Z', expiry: '2026-10-18T13:00:00Z', location: 'Pluto Relay' },
      calendar: { resurgence: [{ ...rotation, from: '2026-09-03T18:00:00.000Z', to: '2026-10-01T18:00:00.000Z' }], resurgence_current: { ...rotation, sets: ['protea_prime_set', 'velox_prime_set'] },
        primes: { protea_prime_set: { name: 'Protea Prime', vaulted: false, est_vault_date: '2026-11-12' } } },
      event_rewards: { goals: { a: { id: 'a', source: 'goal', title: 'Goal', starts_at: '2026-10-07T16:00:00Z', ends_at: '2026-10-21T16:00:00Z', completeness: 'partial',
        groups: [{ kind: 'final', rewards: [{ unique: '/a', name: 'Primed Fury', slug: 'primed_fury', quantity: 1 }] }] } } },
    } as Partial<Market>);
    // Not the finished rotation, and not the estimated vaulting.
    expect(affectingCount(data, owned('protea_prime_set', 'primed_fury'), NOW, [])).toBe(2);
    expect(affectingCount(data, owned('protea_prime_set', 'primed_fury'), NOW, ['event'])).toBe(1);
    expect(affectingCount(data, owned('other'), NOW, [])).toBe(0);
    // The Baro page leaves out the visit it already shows, whatever is hidden.
    const visit = { ...data, baro: { ...data.baro!, inventory: [{ item: 'Primed Fury', slug: 'primed_fury', ducats: 1, credits: 1 }], inventory_for: data.baro!.activation } } as Market;
    expect(affectingCount(visit, owned('primed_fury'), NOW, [])).toBe(2);
    expect(affectingCount(visit, owned('primed_fury'), NOW, [], true)).toBe(1);
    expect(affectingCount(data, owned(), NOW, [])).toBe(0);
    expect(affectingCount(null, owned('protea_prime_set'), NOW, [])).toBe(0);
  });

  it('turns a live Darvo deal into a one-day event', () => {
    const [deal] = calendarEvents(market({ de: { deals: [{ item: 'Tenno Sword Shield', expiry: '2026-10-13T15:00:00Z', discount: 90, sale_price: 15 }] } }), null, NOW);
    expect(deal.text).toEqual({ kind: 'deal', item: 'Tenno Sword Shield', discount: 90, price: 15 });
    expect(deal.to! - deal.from).toBe(86_400_000);
  });
});
