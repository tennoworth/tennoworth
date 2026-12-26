import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import type { Market } from '../../contracts/data';
import type { SettingKey, SettingsStore } from '../../contracts/state-store';
import CalendarView from './CalendarView.svelte';
import type { CalendarEvent } from '../../domain/calendar-events';

afterEach(cleanup);

const NOW = Date.parse('2026-10-13T09:00:00Z');
const market = {
  updated_at: '2026-10-12T23:02:00Z', platform: 'pc', item_count: 0, catalog_count: 0, catalog: {}, items: {},
  baro: { activation: '2026-10-16T13:00:00Z', expiry: '2026-10-18T13:00:00Z', location: 'Pluto Relay' },
  calendar: { resurgence_current: { from: '2026-10-01T18:00:00.000Z', to: '2026-10-29T18:00:00.000Z', frames: ['protea_prime_set'] } },
  de: { deals: [{ item: 'Tenno Sword Shield', expiry: '2026-10-13T15:00:00Z' }] },
} as Market;
const feed = { version: 1, updated_at: '2026-10-11T19:00:00Z', messages: [{ id: 'bronco', title: 'Bronco Prime Barrel: 45 → 25 Ducats', body: 'Exchange spare barrels.', source_url: 'https://forums.warframe.com/', starts_at: '2026-10-11T00:00:00Z', ends_at: '2026-10-15T15:00:00Z' }] };

function store(initial: Partial<Record<SettingKey, string>> = {}): SettingsStore & { saved: Record<string, string> } {
  const saved: Record<string, string> = { ...initial };
  return {
    saved, mode: 'local', hydrate: async () => {},
    getSetting: (key: SettingKey) => saved[key] ?? null,
    setSetting: vi.fn(async (key: SettingKey, value: string) => { saved[key] = value; }),
  };
}

describe('CalendarView', () => {
  it('opens on the board and counts down to the soonest confirmed moment, a deadline included', async () => {
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', loadAnnouncements: async () => feed } });
    const next = screen.getByRole('region', { name: 'Next up' });
    expect(await within(next).findByText('Bronco Prime Barrel: 45 → 25 Ducats')).toBeTruthy();
    expect(within(next).getByText('Ends in')).toBeTruthy();
    expect(within(next).getByText('2d 06h')).toBeTruthy();
    // Darvo starts hidden; estimates are labelled.
    expect(screen.queryByText(/Tenno Sword Shield/)).toBeNull();
    expect(screen.getAllByText('est.').length).toBeGreaterThan(0);
  });

  it('remembers the view and the hidden kinds', async () => {
    const settings = store();
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', store: settings } });
    await fireEvent.click(screen.getByRole('button', { name: 'Lanes' }));
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Baro Ki’Teer' }));
    expect(JSON.parse(settings.saved.calendar)).toEqual({ view: 'lanes', hidden: ['deal', 'baro'] });
    cleanup();
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', store: settings } });
    expect(screen.getByRole('button', { name: 'Lanes' }).getAttribute('aria-pressed')).toBe('true');
    expect(screen.queryByRole('button', { name: /Baro Ki’Teer at Pluto Relay/ })).toBeNull();
  });

  it('ignores a corrupt saved choice', () => {
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', store: store({ calendar: '{not json' }) } });
    expect(screen.getByRole('button', { name: 'Board' }).getAttribute('aria-pressed')).toBe('true');
  });

  it('keeps focus on a chosen day and lists what happens on it', async () => {
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', store: store({ calendar: '{"view":"month","hidden":["deal"]}' }) } });
    const friday = screen.getByRole('button', { name: /^Friday 16 October, 2 events/ });
    friday.focus();
    await fireEvent.click(friday);
    expect(document.activeElement).toBe(friday);
    expect(friday.getAttribute('aria-pressed')).toBe('true');
    const day = screen.getByRole('region', { name: 'Selected day' });
    expect(within(day).getByText('Baro Ki’Teer at Pluto Relay')).toBeTruthy();
    expect(within(day).getAllByText('DE worldState')).toHaveLength(2);
  });

  it('still shows the game calendar when the notice feed fails', async () => {
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted', loadAnnouncements: async () => { throw new Error('offline'); } } });
    const next = screen.getByRole('region', { name: 'Next up' });
    expect(await within(next).findByText('Baro Ki’Teer at Pluto Relay')).toBeTruthy();
  });

  it('says on desktop how many held items an event touches', async () => {
    const owned = new Map([['protea_prime_set|', { slug: 'protea_prime_set', count: 1, name: '', type: '', subtype: null, kept_lvl: null, leveled: 0 }]]);
    const listed = { ...market, calendar: { resurgence_current: { ...market.calendar!.resurgence_current!, sets: ['protea_prime_set'] } },
      de: { vault_rotation: [{ activation: '2026-10-01T18:00:00Z', expiry: '2026-10-29T18:00:00Z', items: ['/Lotus/StoreItems/Powersuits/Protea/ProteaPrime'] }] } } as Market;
    render(CalendarView, { props: { market: listed, owned, now: NOW, surface: 'desktop' } });
    expect(screen.getByText('You hold 1 affected item')).toBeTruthy();
  });
});

describe('CalendarView with routines', () => {
  const resets: CalendarEvent[] = [{
    id: 'routine-weekly-2026-10-12', kind: 'routine', from: Date.parse('2026-10-19T00:00:00Z'), to: null,
    text: { kind: 'routine', cadence: 'weekly', open: ['Archon Hunt', 'Review Nightwave acts', 'Maroo’s Ayatan Treasure Hunt', 'Paladino'], total: 6 },
    estimate: false, source: 'routine',
  }, {
    id: 'routine-daily-2026-10-13', kind: 'routine', from: Date.parse('2026-10-14T00:00:00Z'), to: null,
    text: { kind: 'routine', cadence: 'daily', open: ['Complete the Sortie'], total: 5 },
    estimate: false, source: 'routine',
  }];

  it('shows a reset with what is open, keeps it out of Next up, and opens Routines', async () => {
    const onopenroutines = vi.fn();
    render(CalendarView, { props: { market, now: NOW, surface: 'desktop', loadAnnouncements: async () => feed, extra: resets, onopenroutines } });
    expect(screen.getByRole('checkbox', { name: 'My routines' })).toBeTruthy();
    const next = screen.getByRole('region', { name: 'Next up' });
    // The daily reset is sooner, but Next up is for the market.
    expect(await within(next).findByText('Bronco Prime Barrel: 45 → 25 Ducats')).toBeTruthy();
    expect(within(next).queryByText(/Daily reset/)).toBeNull();
    const tile = screen.getByRole('button', { name: /Weekly reset · 4 of 6 still open/ });
    await fireEvent.click(tile);
    expect(screen.getByText('Still open: Archon Hunt, Review Nightwave acts, Maroo’s Ayatan Treasure Hunt and 1 more.')).toBeTruthy();
    expect(screen.getByText('Your routines')).toBeTruthy();
    expect(tile.textContent).toContain('in 5d');
    await fireEvent.click(screen.getByRole('button', { name: 'Open routines' }));
    expect(onopenroutines).toHaveBeenCalledOnce();
  });

  it('counts the last hour before a reset in minutes', () => {
    render(CalendarView, { props: { market, now: Date.parse('2026-10-13T23:44:00Z'), surface: 'desktop', extra: resets } });
    expect(screen.getByRole('button', { name: /Daily reset/ }).textContent).toContain('0h 16m');
  });

  it('hides routines with their checkbox and never offers them on the hosted site', async () => {
    render(CalendarView, { props: { market, now: NOW, surface: 'desktop', extra: resets } });
    await fireEvent.click(screen.getByRole('checkbox', { name: 'My routines' }));
    expect(screen.queryByRole('button', { name: /Weekly reset/ })).toBeNull();
    cleanup();
    render(CalendarView, { props: { market, now: NOW, surface: 'hosted' } });
    expect(screen.queryByRole('checkbox', { name: 'My routines' })).toBeNull();
  });
});

// Calendar is the one place that lists what is coming, so every fact the lists
// on Baro and Routines carried has to be here.
describe('CalendarView on the desktop', () => {
  const at = '2026-10-12T00:00:00Z';
  const goal = (id: string, completeness: 'complete' | 'partial' | 'unknown', slug: string) => ({
    id, source: 'goal' as const, title: `Goal ${id}`, starts_at: '2026-10-14T16:00:00Z', ends_at: '2026-10-21T16:00:00Z', completeness,
    groups: completeness === 'unknown' ? [] : [{ kind: 'final' as const, credits: 50000, rewards: [{ unique: '/a', name: 'Primed Fury', slug, quantity: 1 }, { unique: '/b', name: 'Forma', quantity: 1 }] }],
  });
  const pack = (name: string) => `/Lotus/Types/StoreItems/Packages/MegaPrimeVault/MPV${name}PrimeSinglePack`;
  const full = {
    ...market,
    baro: { ...market.baro!, inventory: [{ item: 'Primed Fury', slug: 'primed_fury', ducats: 350 }, { item: 'Ki’Teer Sekhara', ducats: 200 }], inventory_for: '2026-10-16T13:00:00Z' },
    calendar: { ...market.calendar, primes: { protea_prime_set: { name: 'Protea Prime', vaulted: true }, epitaph_prime_set: { name: 'Epitaph Prime', vaulted: true } } },
    de: { ...market.de, vault_rotation: [{ activation: '2026-10-01T18:00:00Z', expiry: '2026-10-29T18:00:00Z', items: [pack('Protea'), pack('Epitaph'), '/Lotus/StoreItems/Types/Items/ShipDecos/ProteaPrimeBobbleHead'] }] },
    event_rewards: { goals: { sure: goal('sure', 'complete', 'primed_fury'), part: goal('part', 'partial', 'primed_fury'), blank: goal('blank', 'unknown', '') } },
    surface_provenance: { 'world.goals': { disposition: 'published_fresh', attempted_at: at, data_fetched_at: at } },
  } as unknown as Market;
  const holding = (...slugs: string[]) => new Map(slugs.map((slug) => [`${slug}|`, { slug, count: 1, name: '', type: '', subtype: null, kept_lvl: null, leveled: 0 }]));
  const board = (props: Record<string, unknown> = {}) => render(CalendarView, { props: { market: full, owned: holding('primed_fury', 'epitaph_prime_set'), now: NOW, surface: 'desktop', ...props } });
  const open = async (name: RegExp) => {
    const head = screen.getByRole('button', { name });
    await fireEvent.click(head);
    return head.parentElement!.textContent!.replace(/\s+/g, ' ');
  };

  it('says what Baro brings and which of it you hold', async () => {
    board();
    const baro = await open(/Baro Ki’Teer at Pluto Relay/);
    expect(baro).toContain('in 3d');
    expect(baro).toContain('2 items');
    expect(baro).toContain('You hold 1 affected item');
  });

  it('says when his stock is not published, and does not call it unaffecting', async () => {
    board({ market: { ...full, baro: market.baro } });
    const baro = await open(/Baro Ki’Teer at Pluto Relay/);
    expect(baro).toContain('manifest not published yet');
    expect(baro).toContain('reach unknown');
    expect(baro).toContain('His item list is not published yet');
    expect(baro).not.toContain('Nothing you hold is affected');
  });

  it('counts the weapons in a rotation, not only its Warframes', async () => {
    board();
    const rotation = await open(/Prime Resurgence: Protea Prime/);
    expect(rotation).toContain('3 packs');
    expect(rotation).toContain('You hold 1 affected item');
  });

  it('counts a held relic Varzia sells, and says what her supply does to it', async () => {
    const relic = '/Lotus/StoreItems/Types/Game/Projections/T3VoidProjectionProteaVaultABronze';
    const items = [...full.de!.vault_rotation![0].items!, relic];
    const offer = { ...market.calendar!.resurgence_current!, sets: ['protea_prime_set', 'epitaph_prime_set'], relics: ['neo_h5_relic'] };
    const selling = (paths: string[]) => ({ ...full, calendar: { ...full.calendar, resurgence_current: offer }, de: { ...full.de, vault_rotation: [{ ...full.de!.vault_rotation![0], items: paths }] } });
    board({ market: selling(items), owned: holding('neo_h5_relic') });
    const rotation = await open(/Prime Resurgence: Protea Prime/);
    expect(rotation).toContain('You hold 1 affected item.');
    expect(rotation).toContain('Fresh supply tends to keep those relics and their parts cheap until the rotation ends.');
    expect(rotation).not.toMatch(/recover/);
    cleanup();
    board({ market: selling([...items, relic.replace('T3', 'T4')]), owned: holding('other') });
    const partial = await open(/Prime Resurgence: Protea Prime/);
    expect(partial).toContain('Nothing you hold is affected, apart from a relic we could not identify.');
    expect(partial).not.toContain('reach unknown');
  });

  it('lists a rotation only DE has announced', () => {
    board({ market: { ...full, calendar: { primes: full.calendar!.primes } } });
    expect(screen.getByRole('button', { name: /Prime Resurgence: Protea Prime and Epitaph Prime/ })).toBeTruthy();
  });

  it('separates sure, partial and unknown event rewards', async () => {
    board();
    const sure = await open(/Goal sure/);
    expect(sure).toContain('2 item rewards · 50,000 credits');
    expect(sure).toContain('You hold 1 affected item');
    expect(screen.getByRole('button', { name: /Goal part/ }).textContent).toContain('partial coverage');
    expect(screen.getByRole('button', { name: /Goal blank/ }).textContent).toContain('fixed rewards unknown');
    expect(screen.getByRole('button', { name: /Goal sure/ }).textContent).not.toMatch(/coverage|reward data/);
    const part = await open(/Goal part/);
    expect(part).toContain('partial coverage');
    expect(part).toContain('affects at least 1 you hold');
    const blank = await open(/Goal blank/);
    expect(blank).toContain('fixed rewards unknown');
    expect(blank).toContain('reach unknown');
    expect(blank).not.toContain('Nothing you hold is affected');
  });

  it('asks for a scan when there is no inventory', () => {
    // What the shell passes until the first scan.
    board({ owned: new Map() });
    for (const name of [/Goal sure/, /Baro Ki’Teer at/, /Prime Resurgence/]) expect(screen.getByRole('button', { name }).textContent).toContain('scan to check');
    expect(screen.queryByText('Nothing you hold is affected.')).toBeNull();
  });

  it('does not say nothing is held when only a rotation’s Warframes are known', async () => {
    board({ market: { ...full, de: undefined }, owned: holding('epitaph_prime_set') });
    const rotation = await open(/Prime Resurgence: Protea Prime/);
    expect(rotation).toContain('reach unknown');
    expect(rotation).toContain('We don’t have the full list of what Varzia sells in this rotation.');
    expect(rotation).not.toContain('Nothing you hold is affected');
  });

  it('agrees with Next up on the time left', () => {
    const goals = { late: { ...goal('late', 'complete', 'primed_fury'), starts_at: '2026-10-12T00:00:00Z', ends_at: '2026-10-14T21:00:00Z' } };
    board({ market: { ...full, event_rewards: { goals } } });
    expect(screen.getByRole('region', { name: 'Next up' }).textContent).toContain('1d 12h');
    expect(screen.getByRole('button', { name: /Goal late/ }).textContent).toContain('1d left');
  });

  it('lists an unnamed event that rewards something held', () => {
    const goals = { mute: { ...goal('mute', 'complete', 'primed_fury'), title: '' } };
    board({ market: { ...full, event_rewards: { goals } } });
    expect(screen.getByRole('button', { name: /In-game event.*You hold 1 affected item/ })).toBeTruthy();
    cleanup();
    board({ market: { ...full, event_rewards: { goals } }, owned: holding('other') });
    expect(screen.queryByRole('button', { name: /In-game event/ })).toBeNull();
  });

  it('says how old the reward data is once it is stale', async () => {
    const old = { 'world.goals': { ...full.surface_provenance!['world.goals'], data_fetched_at: '2026-09-22T00:00:00Z' } };
    board({ market: { ...full, surface_provenance: old } });
    expect(screen.getByRole('button', { name: /Goal sure/ }).textContent).toContain('reward data 21d old');
    expect(screen.getByRole('button', { name: /Baro Ki’Teer at/ }).textContent).not.toContain('reward data');
    expect(await open(/Goal sure/)).toContain('reward data 21d old');
  });

  it('shows Darvo, without letting his daily deal take Next up', () => {
    board();
    expect(screen.getByRole('button', { name: /Darvo: Tenno Sword Shield/ }).textContent).toContain('6h left');
    expect(within(screen.getByRole('region', { name: 'Next up' })).queryByText(/Darvo/)).toBeNull();
  });

  it('brings Darvo back for a choice saved while he was hidden by default, once', async () => {
    const settings = store({ calendar: '{"view":"board","hidden":["deal","baro"]}' });
    board({ store: settings });
    expect(screen.getByRole('button', { name: /Darvo/ })).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Baro Ki’Teer at/ })).toBeNull();
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Darvo deals' }));
    cleanup();
    board({ store: settings });
    expect(screen.queryByRole('button', { name: /Darvo/ })).toBeNull();
  });
});
