import { describe, expect, it } from 'vitest';
import contract from '../../../tests/fixtures/notifications/contracts.json';
import vaultCases from '../../../tests/fixtures/notifications/vault.json';
import { NOTIFICATIONS_EVENT, MARKET_REFRESHED_EVENT, HISTORY_REFRESHED_EVENT } from '../contracts/events';
import { NOTIFICATION_CATEGORIES } from '../contracts/desktop';
import { calendarEvents } from '../domain/calendar-events';
import type { Market, OwnedRecord, VaultRotation } from '../contracts/data';
import eventCase from '../../../tests/fixtures/notifications/events.json';

describe('notification contracts shared with Rust', () => {
  it('uses the same event names and categories', () => {
    expect(NOTIFICATIONS_EVENT).toBe(contract.event);
    expect(MARKET_REFRESHED_EVENT).toBe(contract.market_event);
    expect(HISTORY_REFRESHED_EVENT).toBe(contract.history_event);
    expect([...NOTIFICATION_CATEGORIES]).toEqual(contract.categories);
  });
  for (const c of vaultCases) it(c.name, () => {
    const held = new Map(c.held.map(slug => [slug, { slug, count: 1 } as OwnedRecord]));
    const rotation = { ...(c.rotation as VaultRotation), activation: '2026-08-28T18:00:00Z', expiry: '2026-09-25T18:00:00Z' };
    const market = { ...(c.market as unknown as Market), de: { vault_rotation: [rotation] } };
    const vault = calendarEvents(market, null, Date.parse('2026-08-22T00:00:00Z'), held).find(event => event.kind === 'resurgence')!;
    expect((vault.affects?.length ?? 0) > 0).toBe(c.expected.length > 0);
  });
});
// The native reminder decides which events to notify about from this fixture
// (reminders::event_relevance_matches_the_frontend_fixture); the calendar must
// mark the same events as touching what the player holds. A partial reward list
// with a hit counts; an unknown one and an unrelated one do not.
it('calendar relevance agrees with the native event reminder', () => {
  const held = new Map(eventCase.held.map((slug) => [slug, { slug, count: 1 } as OwnedRecord]));
  const relevant = calendarEvents(eventCase.market as unknown as Market, null, Date.parse(eventCase.now), held)
    .filter((event) => event.reach === 'hits' || event.reach === 'partial-hits')
    .map((event) => (event.text.kind === 'event' ? event.text.title : event.text.kind));
  expect(relevant).toEqual(eventCase.expected);
});
