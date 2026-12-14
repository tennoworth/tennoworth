// The part of a snapshot a native operation reads: the top-level keys it
// declares and, of each item, only the fields any of them read. Both lists are
// fixtures the Rust tests replay, so trimming them cannot change an answer.
// The whole snapshot serialises to megabytes per call on the UI thread.
import type { Market } from '../contracts/data';
import itemFields from '../../../tests/fixtures/planners/item-fields.json' with { type: 'json' };
import marketKeys from '../../../tests/fixtures/planners/market-keys.json' with { type: 'json' };

export type DeclaredOperation = keyof typeof marketKeys;

const projected = new WeakMap<Market, Record<string, unknown>>();

function projectedItems(market: Market): Record<string, unknown> {
  let items = projected.get(market);
  if (!items) {
    items = Object.fromEntries(Object.entries(market.items ?? {}).map(([slug, entry]) => [slug,
      entry && typeof entry === 'object' && !Array.isArray(entry)
        ? Object.fromEntries(itemFields.filter((key) => key in entry).map((key) => [key, (entry as unknown as Record<string, unknown>)[key]]))
        : entry,
    ]));
    projected.set(market, items);
  }
  return items;
}

export function declaredMarket(operation: DeclaredOperation, market: Market): Record<string, unknown> {
  return Object.fromEntries(marketKeys[operation].filter((key) => key in market)
    .map((key) => [key, key === 'items' ? projectedItems(market) : market[key as keyof Market]]));
}
