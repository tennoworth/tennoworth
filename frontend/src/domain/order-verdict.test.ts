import { describe, expect, it } from 'vitest';
import type { HealthInput, HealthKind, OrderQuantity } from '../contracts/generated/web';
import { assessListings } from './listing-health';
import { DEFAULT_PRICE_RULE } from './price-rule';
import fixture from '../../../tests/fixtures/order-verdict/cases.json';

// The verdicts are native (market_domain::holdings, which reads these cases
// too); the page shows them through the health check, which must word each as
// the fixture says, offering a one-click fix only where the case allows it.
interface Order { id: string; slug: string; quantity: number; subtype?: string; rank?: number }
interface Case { name: string; input: { orders?: Order[] | null }; expect: { orders: Record<string, OrderQuantity>; issues: unknown[] }; muted?: string[] }

describe('order verdicts in the health check', () => {
  it.each((fixture.cases as unknown as Case[]).map(c => [c.name, c] as const))('%s', (_, c) => {
    const orders = (c.input.orders ?? []).filter(o => o.id in c.expect.orders).map((o): HealthInput => ({
      id: o.id, slug: o.slug, name: o.slug, quantity: o.quantity, type: 'sell', rank: o.rank ?? null, subtype: o.subtype ?? null,
      verdict: c.expect.orders[o.id],
    } as HealthInput));
    const prefs = { rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: (c.muted ?? []) as HealthKind[] };
    const { issues } = assessListings(orders, prefs);
    expect(issues.map(i => ({ id: i.id, kind: i.kind, current: i.current, suggested: i.suggested, fixable: i.fixable, certain: i.certain }))).toEqual(c.expect.issues);
  });
});
