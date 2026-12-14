// The desktop's calls into the native market domain (evaluate_domain): the
// typed request envelope, and the inventory, trade-session, advisor and planner
// operations built on it. Each sends only what the native side reads.
import { resolveInvoke, rethrowInvoke } from './runtime';
import type { BaroStock, Inventory, Market, MarketItemEntry, OwnedRecord } from '../contracts/data';
import type { Catalogs } from '../contracts/catalogs';
import { resolveMarketTiers, unrankedOwned } from '../domain/market';
import type {
  AdvisorRequest, BuildPath, BuildPlan, DomainRequest, DomainResponse, DucatPlan, OwnedItem, RecipeEntry,
  RelicPlanEntry, ScoringMarketEntry, ScrapCandidate, SessionRequest, SetPart, SetReco, CompleteSet,
} from '../contracts/generated/domain';
import type { SessionCandidate, SessionPlan } from '../domain/trade-session';
import { declaredMarket, type DeclaredOperation } from '../domain/declared-market';

type Operation = DomainRequest['operation'];
type Input<K extends Operation> = Extract<DomainRequest, { operation: K }>['input'];
type Output<K extends Operation> = Extract<DomainResponse, { operation: K }>['result'];

export async function callDomain<K extends Operation>(operation: K, input: Input<K>): Promise<Output<K>> {
  try {
    const response = await resolveInvoke()<DomainResponse>('evaluate_domain', { request: { operation, input } });
    if (!response || response.operation !== operation) throw new Error('The calculation returned an unexpected response. Try again.');
    return response.result as Output<K>;
  } catch (error) { rethrowInvoke(error); }
}

export async function evaluateTradeSession(request: Omit<SessionRequest, 'candidates'> & { candidates: SessionCandidate[] }): Promise<SessionPlan> {
  const result = await callDomain('trade_session', { ...request, candidates: request.candidates.map(row => ({ ...row, subtype: row.subtype ?? undefined, holds: row.holds ?? undefined, verdict: row.verdict ?? undefined })) });
  const candidates = new Map(request.candidates.map(row => [row.key, row]));
  const rows = result.rows.map(row => {
    const source = candidates.get(row.key);
    if (!source) throw new Error('The trade suggestion contains an unknown item. Recalculate before listing.');
    return { ...row, market: source.market };
  });
  return { ...result, rows };
}

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export function evaluateAdvisor(request: AdvisorRequest) {
  const slugs = [...new Set(request.slugs)];
  const select = (items: unknown, project: (value: unknown) => unknown = value => value) => object(items)
    ? Object.fromEntries(slugs.filter(slug => Object.hasOwn(items, slug)).map(slug => [slug, project(items[slug])]))
    : items;
  // Advice only consumes these price/calendar fields and daily medians. Sending
  // the whole public archive copies thousands of unrelated item histories.
  const market = object(request.market) ? {
    items: select(request.market.items),
    calendar: request.market.calendar,
    set_to_parts: request.market.set_to_parts,
  } : request.market;
  const history = object(request.history) ? {
    start: request.history.start,
    items: select(request.history.items, series => object(series) ? { median: series.median } : series),
  } : request.history;
  return callDomain('advisor', { ...request, slugs, market, history });
}

export async function normalizeInventoryNative(data: Inventory, catalogs: Catalogs, market: Market) {
  const result = await callDomain('normalize_inventory', {
    inventory: data,
    catalog: [...catalogs.uniqueToInfo].map(([path, info]) => [path, { name: info.name, category: info.category ?? null }]),
    market: {
      catalog: market.catalog ?? {},
      path_to_info: Object.fromEntries(Object.entries(market.path_to_info ?? {}).map(([path, info]) => [path, { ...info, category: info.category ?? null }])),
      subtypes: Object.fromEntries(Object.entries(market.items ?? {}).flatMap(([slug, entry]) => entry.subtypes?.length ? [[slug, entry.subtypes]] : [])),
    },
  });
  return { owned: new Map(result.owned), unresolved: result.unresolved, flatCount: result.flat_count };
}

export async function scoreInventoryNative(owned: Map<string, OwnedRecord>, market: Market, reserveCopies: number, sparesOnly: boolean, availability?: ReadonlyMap<string, number>) {
  const entries = [...owned].map(([key, rec]) => ({ key, rec, base: market.items[rec.slug] }));
  const resolved = resolveMarketTiers(entries.map(({ rec, base }) => ({
    mode: 'row',
    item: base ?? null,
    subtype: rec.subtype ?? undefined,
    rank: rec.rank != null ? rec.rank : undefined,
    bulk: false,
    apply_variant: false,
  })));
  const items: Record<string, ScoringMarketEntry> = {};
  entries.forEach(({ key, rec }, index) => {
    const answer = resolved[index];
    const m = answer?.entry as MarketItemEntry | undefined;
    if (!m) return;
    // A variant or a rank priced apart goes under its owned key, which the
    // scorer reads before the slug (and for a rank, instead of it).
    items[answer?.from_base ? rec.slug : key] = {
      vol: m.vol ?? null, low_sell: m.low_sell ?? null, avg: m.avg ?? null,
      median_now: m.median_now ?? null, median_90d: m.median_90d ?? null, thin_median: m.thin_median ?? null,
      low5_avg: m.low5_avg ?? null, ducats: m.ducats ?? null,
      donch_top_90d: m.donch_top_90d ?? null, donch_bot_90d: m.donch_bot_90d ?? null,
      vol_28d: m.vol_28d ?? null,
      top_buy: m.top_buy ?? null, medians_7d: Array.isArray(m.medians_7d) ? m.medians_7d : [],
    };
  });
  const rows = await callDomain('score_inventory', {
    owned: [...owned].map(([key, rec]): [string, OwnedItem] => [key, { ...rec, subtype: rec.subtype ?? null, kept_lvl: rec.kept_lvl ?? null, leveled: rec.leveled ?? 0 }]),
    market: { items, usage: market.usage ?? {}, set_to_parts: Object.fromEntries(Object.entries(market.set_to_parts ?? {}).map(([slug, entry]) => [slug, { parts: Array.isArray(entry?.parts) ? entry.parts : [] }])) },
    reserve_copies: reserveCopies,
    spares_only: sparesOnly,
    availability: availability ? Object.fromEntries(availability) : undefined,
  });
  return new Map(rows.map(row => [row.key, row]));
}

// Each planner reads only these parts of the snapshot. Sending the whole
// snapshot serialized ~3 MB on the UI thread per call; the native tests run
// every planner on the bundled snapshot with and without the rest.
function plannerMarket(operation: DeclaredOperation, market: Market | null) {
  return market && declaredMarket(operation, market);
}

function records(owned: Map<string, OwnedRecord> | null | undefined) {
  return Array.from(owned ? unrankedOwned(owned).values() : [], ({ slug, name, count, subtype }) => ({ slug, name, count, subtype: subtype ?? null }));
}
export function relicPlan(owned: Map<string, OwnedRecord> | null, market: Market | null, limit = 3): Promise<RelicPlanEntry[]> {
  // The plan reads only the relics held intact: their rows, their reward
  // tables, and the prices of each relic and its rewards. The request carries
  // just that, so a player with no intact relic sends almost nothing, and one
  // with many stays inside the startup payload budget
  // (tests/browser/performance.spec.ts). The native declared-keys test runs the
  // plan on the same projection, so a planner that reads more changes its
  // answer there.
  const intact = records(owned).filter(row => row.subtype === 'intact');
  const full = plannerMarket('relic_plan', market);
  const limitOrAll = Number.isFinite(limit) ? limit : (owned?.size ?? 0);
  if (!full) return callDomain('relic_plan', { owned: intact, market: full, limit: limitOrAll });
  const held = new Set(intact.map(row => row.slug));
  const tables = object(full.relic_rewards) ? Object.entries(full.relic_rewards).filter(([slug]) => held.has(slug)) : [];
  const priced = new Set([...held, ...tables.flatMap(([, table]) => Array.isArray(table) ? table.map(reward => object(reward) ? reward.reward_slug : null) : [])]);
  const items = object(full.items) ? Object.fromEntries(Object.entries(full.items).filter(([slug]) => priced.has(slug))) : full.items;
  return callDomain('relic_plan', { owned: intact, market: { ...full, items, ...(object(full.relic_rewards) ? { relic_rewards: Object.fromEntries(tables) } : {}) }, limit: limitOrAll });
}
export function setRecos(owned: Map<string, OwnedRecord> | null, market: Market | null, limit = 24): Promise<SetReco[]> {
  // The planner reads only sets with a loose part owned: their parts, the
  // owned loose copies of those parts, and the prices of each set and part.
  // The whole item map was the largest single part of the startup payload
  // (tests/browser/performance.spec.ts); the native declared-keys test runs the
  // planner on the same projection.
  const limitOrAll = Number.isFinite(limit) ? limit : Object.keys(market?.set_to_parts ?? {}).length;
  const full = plannerMarket('set_recos', market);
  if (!full || !object(full.set_to_parts)) return callDomain('set_recos', { owned: records(owned), market: full, limit: limitOrAll });
  const loose = records(owned).filter(row => !row.subtype);
  const have = new Set(loose.map(row => row.slug));
  const partSlugs = (set: unknown) => object(set) && Array.isArray(set.parts) ? set.parts.map(part => object(part) ? part.slug : null) : [];
  const sets = Object.entries(full.set_to_parts).filter(([, set]) => partSlugs(set).some(slug => typeof slug === 'string' && have.has(slug)));
  const slugs = new Set<unknown>(sets.flatMap(([slug, set]) => [slug, ...partSlugs(set)]));
  const items = object(full.items) ? Object.fromEntries(Object.entries(full.items).filter(([slug]) => slugs.has(slug))) : full.items;
  return callDomain('set_recos', {
    owned: loose.filter(row => slugs.has(row.slug)),
    market: { ...full, items, set_to_parts: Object.fromEntries(sets) },
    limit: limitOrAll,
  });
}
export function completeSets(owned: Map<string, OwnedRecord> | null, market: Market | null): Promise<CompleteSet[]> {
  // Only sets whose every part is owned can be whole, so the request carries
  // just those sets and their prices rather than the whole snapshot.
  const full = plannerMarket('complete_sets', market);
  if (!full || !market) return callDomain('complete_sets', { owned: records(owned), market: full, limit: null });
  const have = new Set(Array.from(owned?.values() ?? [], row => row.slug));
  const sets = Object.entries(market.set_to_parts ?? {}).filter(([, set]) => set.parts.length > 0 && set.parts.every(part => have.has(part.slug)));
  const slugs = new Set(sets.flatMap(([slug, set]) => [slug, ...set.parts.map(part => part.slug)]));
  const items = full.items as Record<string, unknown>;
  return callDomain('complete_sets', {
    owned: records(owned).filter(row => !row.subtype && slugs.has(row.slug)),
    market: { ...full, set_to_parts: Object.fromEntries(sets), items: Object.fromEntries([...slugs].filter(slug => slug in items).map(slug => [slug, items[slug]])) },
    limit: null,
  });
}
export async function ducatPlan(owned: Map<string, OwnedRecord> | null, market: Market | null, target: number, availability?: ReadonlyMap<string, number>): Promise<{ candidates: ScrapCandidate[]; plan: DucatPlan }> {
  const availableOwned = availability && owned ? new Map([...owned].map(([key, row]) => [key, { ...row, count: availability.get(key) ?? 0 }])) : owned;
  const result = await callDomain('ducat_plan', { quantitiesAreAvailable: !!availability, owned: records(availableOwned), market: plannerMarket('ducat_plan', market), target, keepAbove: null });
  const hydrate = (candidate: Omit<ScrapCandidate, 'ducatsPerPlat'> & { ducatsPerPlat: number | null }): ScrapCandidate => ({ ...candidate, ducatsPerPlat: candidate.ducatsPerPlat ?? Infinity });
  return { candidates: result.candidates.map(hydrate), plan: { ...result.plan, picks: result.plan.picks.map(hydrate), heldBack: result.plan.heldBack.map(hydrate) } };
}
export function buildPlan(setSlug: string, setName: string, parts: SetPart[], market: Market | null, owned: Map<string, OwnedRecord> | null, recipes: Record<string, RecipeEntry> | null | undefined): Promise<{ plan: BuildPlan; cheapest: BuildPath | null }> {
  return callDomain('build_plan', { setSlug, setName, parts, market: plannerMarket('build_plan', market), owned: records(owned), recipes: recipes ?? null });
}

export function baroValue(stock: BaroStock[], market: Market | null, owned: Map<string, OwnedRecord> | null) {
  return callDomain('baro_value', { stock, market: plannerMarket('baro_value', market), owned: owned ? records(owned) : null });
}
