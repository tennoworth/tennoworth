import { describe, it, expect } from 'vitest';
import { ordersScan, type HeldInventory } from './scan-evidence';
import { assessListings } from '../../domain/listing-health';
import type { OwnedRecord } from '../../contracts/data';

const NOW = Date.UTC(2026, 11, 9, 12);
const record = (slug: string, count: number, extra: Partial<OwnedRecord> = {}): OwnedRecord =>
  ({ count, name: slug, type: 'Misc', slug, subtype: null, kept_lvl: null, leveled: 0, ...extra });

function held(source: HeldInventory['source'], unresolved: Record<string, number> = {}): HeldInventory {
  const owned = new Map([
    ['primed_flow|', record('primed_flow', 3)],
    ['primed_flow||5', record('primed_flow', 2, { rank: 5 })],
    ['ember_prime_blueprint|', record('ember_prime_blueprint', 1, { leveled: 1 })],
  ]);
  return { resolved: { owned, unresolved }, source, refreshFailed: false, nativeSnapshotId: 7 };
}

const listing = (slug: string) => ({ id: slug, slug, name: slug, platinum: 10, quantity: 1, type: 'sell' as const, tags: ['prime', 'component'] });

function verdicts(inventory: HeldInventory): string[] {
  const found = ordersScan(inventory);
  const orders = [listing('nikana_prime_blade'), listing('ember_prime_blueprint')];
  const scan = found && { owned: found.owned, failed: found.failed, unresolved: found.unresolved, takenAt: NOW - 60_000, sets: {}, named: ['nikana_prime_blade', 'ember_prime_blueprint'], traded: [] };
  return assessListings(orders, undefined, scan, NOW).issues.map((i) => `${i.slug}:${i.kind}`);
}

describe('ordersScan', () => {
  it('counts tradeable unranked copies by key', () => {
    expect(ordersScan(held('scan'))).toEqual({
      owned: { 'primed_flow|': 3, 'ember_prime_blueprint|': 0 },
      unresolved: 0,
      failed: false,
      snapshotId: 7,
    });
    expect(ordersScan({ ...held('scan'), resolved: { owned: new Map(), unresolved: {} } })).toBeNull();
  });

  it('lets a complete scan taken this session call an item it lacks unowned', () => {
    expect(verdicts(held('scan'))).toEqual(['nikana_prime_blade:not-owned', 'ember_prime_blueprint:not-owned']);
    expect(verdicts(held('scan', { '/Lotus/New/Part': 1 }))).toEqual(['ember_prime_blueprint:not-owned']);
  });

  it('does not take a restored scan for a complete one: it keeps no count of what it could not name', () => {
    expect(ordersScan(held('saved'))?.unresolved).toBeNull();
    expect(verdicts(held('saved'))).toEqual(['ember_prime_blueprint:not-owned']);
  });
});
