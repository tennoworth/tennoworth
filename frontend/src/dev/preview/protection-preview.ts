import type { Market } from '../../contracts/data';
import type { DomainRequest, DomainResponse } from '../../contracts/generated/domain';
import type { Holdings, HoldingsInput, ItemFacts, Listing, Recipe } from '../../contracts/generated/desktop';
import type { ProtectionInventory, ProtectionPlan, ProtectionState } from '../../contracts/protection';

export type Evaluate = (request: DomainRequest) => DomainResponse;

/** What the preview's account holds for `protection_state`. */
export interface PreviewProtection {
  plan: ProtectionPlan;
  reserveCopies: number;
  /** The snapshot the preview treats as its latest scan; null for none. */
  snapshotId: number | null;
  /** The account's sell orders, or null with the reason they are unread. */
  orders: Listing[] | null;
  ordersError?: string;
}

function recipe(market: Market, set: string): Recipe {
  const parts: Record<string, number> = {};
  let error: string | null = market.set_to_parts?.[set]?.parts?.length ? null : `Recipe for ${set} is unresolved; keep its protection until reviewed.`;
  for (const part of market.set_to_parts?.[set]?.parts ?? []) {
    if (!part.quantity) { error ??= `Recipe quantities for ${set} are unresolved.`; continue; }
    if (!market.items[part.slug] || part.slug.endsWith('_set')) { error ??= `Recipe identity for ${set} is unresolved.`; continue; }
    parts[part.slug] = (parts[part.slug] ?? 0) + part.quantity;
  }
  return { parts, error };
}

/**
 * The desktop's `protection_state` for the preview: the rows the view sends,
 * read as the latest scan when they name the preview's snapshot, answered by
 * native holdings compiled to WebAssembly.
 */
export function previewProtection(evaluate: Evaluate, market: Market, account: PreviewProtection, inventory: ProtectionInventory): ProtectionState {
  const latest = account.snapshotId != null && inventory.snapshot_id === account.snapshotId;
  const scan = account.snapshotId == null ? 'missing' : latest ? 'latest' : 'unverified';
  const rows = scan === 'missing' ? [] : inventory.rows;
  const sets = [account.plan.goal, ...(account.orders ?? []).map(order => order.slug)].filter((slug): slug is string => !!slug && (slug === account.plan.goal || slug.endsWith('_set')));
  const recipes = Object.fromEntries(sets.map(set => [set, recipe(market, set)]));
  const named = new Set([...rows.map(row => row.slug), ...(account.orders ?? []).map(order => order.slug), ...Object.keys(account.plan.reserves),
    ...Object.values(recipes).flatMap(r => Object.keys(r.parts))]);
  const items: Record<string, ItemFacts> = {};
  for (const slug of named) {
    const entry = market.items[slug];
    // What the order verdict reads is left unset: the preview judges no order, as the desktop's holdings do not yet.
    if (entry) items[slug] = { subtypes: entry.subtypes ?? [], priced_rank: entry.ranked?.rank ?? null, ranked: entry.ranked != null, scanned: false, named: false };
  }
  const input: HoldingsInput = {
    rows, items, recipes, scan,
    window: { given: {}, settling: {}, received: [], unnamed: false },
    keep: { reserve_copies: account.reserveCopies, reserves: account.plan.reserves, goal: account.plan.goal },
    orders: latest ? account.orders : null,
    orders_error: account.ordersError ?? null,
    book_at_scan: null, started_at: null, evidence: { kind: 'none', gap: 'no_scan' }, unresolved: null,
  };
  // The preview's holdings op words each issue natively (Issue::message).
  const held = evaluate({ operation: 'holdings', input } as unknown as DomainRequest) as unknown as Omit<Holdings, 'issues'> & { issues: string[] };
  return {
    plan: account.plan, snapshot_id: latest ? account.snapshotId : null,
    items: held.items, ranked: held.ranked as ProtectionState['ranked'], issues: held.issues,
    goal_unresolved: held.goal_unresolved, conflicts: held.conflicts,
    rows: held.rows, protectable: held.protectable, unknown: held.unknown, unchecked: held.unchecked, kept_listings: held.kept_listings,
    own_sets: held.own_sets,
  };
}
