import type { Market } from '../../contracts/data';
import type { DomainRequest, DomainResponse } from '../../contracts/generated/domain';
import type { HeldRow, Holdings, HoldingsInput, ItemFacts, Listing, OrderVerdicts, Recipe } from '../../contracts/generated/desktop';
import type { ProtectionInventory, ProtectionPlan, ProtectionState } from '../../contracts/protection';

export type Evaluate = (request: DomainRequest) => DomainResponse;

/** What the preview's account holds for `protection_state`. */
export interface PreviewProtection {
  plan: ProtectionPlan;
  reserveCopies: number;
  keepRanked: boolean;
  /** The snapshot the preview treats as its latest scan; null for none. */
  snapshotId: number | null;
  /** The account's sell orders, or null with the reason they are unread. */
  orders: Listing[] | null;
  ordersError?: string;
  /** Orders listed since the scan, so missing from the book read before it. */
  listedSince?: string[];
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

/** Native holdings over the preview's account, judging its orders as the
 *  desktop does on a scan it watched since. */
function holdings(evaluate: Evaluate, market: Market, account: PreviewProtection, rows: HeldRow[], scan: 'missing' | 'latest' | 'unverified'): Omit<Holdings, 'issues'> & { issues: string[] } {
  const latest = scan === 'latest';
  const sets = [account.plan.goal, ...(account.orders ?? []).map(order => order.slug)].filter((slug): slug is string => !!slug && (slug === account.plan.goal || slug.endsWith('_set')));
  const recipes = Object.fromEntries(sets.map(set => [set, recipe(market, set)]));
  const named = new Set([...rows.map(row => row.slug), ...(account.orders ?? []).map(order => order.slug), ...Object.keys(account.plan.reserves),
    ...Object.values(recipes).flatMap(r => Object.keys(r.parts))]);
  const pathNamed = new Set(Object.values(market.path_to_info ?? {}).map(info => info.slug));
  const items: Record<string, ItemFacts> = {};
  for (const slug of named) {
    const entry = market.items[slug];
    // The sample holds only items a game scan reads (parts, sets, relics,
    // mods and arcanes), so each is one the scan can count.
    if (entry) items[slug] = { subtypes: entry.subtypes ?? [], priced_rank: entry.ranked?.rank || null, ranked: entry.ranked != null, scanned: true, named: pathNamed.has(slug) };
  }
  const input: HoldingsInput = {
    rows, items, recipes, scan,
    window: { given: {}, settling: {}, received: [], unnamed: false },
    keep: { reserve_copies: account.reserveCopies, ranked: account.keepRanked, reserves: account.plan.reserves, goal: account.plan.goal },
    orders: latest ? account.orders : null,
    orders_error: account.ordersError ?? null,
    // The sample's orders were read before its scan began, but for those it
    // says were listed since.
    book_at_scan: Object.fromEntries((account.orders ?? []).filter(order => !account.listedSince?.includes(order.id)).map(order => [order.id, order.quantity])), started_at: null, evidence: latest ? { kind: 'watched' } : { kind: 'none', gap: 'no_scan' }, unresolved: 0,
  };
  // The preview's holdings op words each issue natively (Issue::message).
  return evaluate({ operation: 'holdings', input } as unknown as DomainRequest) as unknown as Omit<Holdings, 'issues'> & { issues: string[] };
}

/** A game scan never holds an assembled set, only its parts; the sample
 *  counts some sets whole, so they stand in as the parts that make them. */
function asScanned(market: Market, rows: HeldRow[]): HeldRow[] {
  const parts = new Map<string, HeldRow>();
  for (const row of rows) {
    const made = row.subtype == null && row.rank == null ? recipe(market, row.slug) : null;
    const each = made && !made.error ? Object.entries(made.parts).map(([slug, quantity]) => ({ ...row, key: slug, slug, count: row.count * quantity, leveled: 0, in_use: 0 })) : [row];
    for (const part of each) {
      const held = parts.get(part.key);
      parts.set(part.key, held ? { ...held, count: held.count + part.count } : part);
    }
  }
  return [...parts.values()];
}

/** The desktop's `order_verdicts` for the preview: the sample's own rows as
 *  its latest scan. */
export function previewOrderVerdicts(evaluate: Evaluate, market: Market, account: PreviewProtection, rows: HeldRow[]): OrderVerdicts {
  if (account.snapshotId == null) return { evidence: { kind: 'none', gap: 'no_scan' }, orders: {}, checked: { count: 0, of: 0 }, watched_until: null };
  const held = holdings(evaluate, market, account, asScanned(market, rows), 'latest');
  return { evidence: { kind: 'watched' }, orders: held.orders, checked: held.listings_checked, watched_until: Date.now() + 24 * 60 * 60 * 1000 };
}

/**
 * The desktop's `protection_state` for the preview: the rows the view sends,
 * read as the latest scan when they name the preview's snapshot, answered by
 * native holdings compiled to WebAssembly.
 */
export function previewProtection(evaluate: Evaluate, market: Market, account: PreviewProtection, inventory: ProtectionInventory, scanned: HeldRow[]): ProtectionState {
  const latest = account.snapshotId != null && inventory.snapshot_id === account.snapshotId;
  const scan = account.snapshotId == null ? 'missing' : latest ? 'latest' : 'unverified';
  const held = holdings(evaluate, market, account, scan === 'missing' ? [] : inventory.rows, scan);
  // What the listings hold is `order_verdicts`' answer, over the sample's
  // whole scan (`scanned`) as a game scan holds it; the allocation keeps the
  // rows the view sends.
  const listings = scan === 'latest' ? holdings(evaluate, market, account, asScanned(market, scanned), scan) : held;
  return {
    plan: account.plan, keep_ranked: account.keepRanked, snapshot_id: latest ? account.snapshotId : null,
    items: held.items, ranked: held.ranked as ProtectionState['ranked'], issues: held.issues,
    goal_unresolved: held.goal_unresolved, conflicts: listings.conflicts, may_conflict: listings.may_conflict, listings_unchecked: listings.listings_unchecked, listings_checked: listings.listings_checked, unchecked_why: listings.unchecked_why,
    rows: held.rows, protectable: held.protectable, unknown: held.unknown, unchecked: held.unchecked,
    own_sets: held.own_sets,
    previous: inventory.previous?.length ? holdings(evaluate, market, account, inventory.previous, scan === 'missing' ? 'unverified' : scan).rows : {},
  };
}
