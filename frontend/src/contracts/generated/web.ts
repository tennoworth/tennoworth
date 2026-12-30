// Derived from Rust wire contracts. Run the binding export test to update.

export type Act = "sell_now" | "wait";

export type Advice = "sell_now" | "hold" | "neutral";

export type AlertReward = { item: string, count: number, };

export type AllocateSetsRequest = { sets: Array<SetToAllocate>,
/**
 * Unranked copies with no subtype, one entry per part. A part listed
 * twice is ambiguous, and no set uses it.
 */
parts: Array<PartStock>, };

export type AllocatedSet = { slug: string,
/**
 * Whole sets the owned parts make.
 */
owned: number,
/**
 * Sets offered for sale, made from the parts' available copies.
 */
copies: number,
/**
 * What one set's worth of parts would sell for together; null when a
 * part has no price.
 */
parts_price: number | null,
/**
 * [`sells_as_set`] on the set and its parts, when the request gave the
 * set's market figures.
 */
set_wins?: boolean, };

export type Appraisal = { dist: Distribution | null,
/**
 * Set when DE published no usable price for this tier.
 */
unavailable?: Unavailable, placement: Placement | null, reroll: RerollRead | null,
/**
 * True when the average is dragged well above the median - the average is
 * then not a typical price and the UI must lead with the median.
 */
skewed: boolean,
/**
 * Notes the UI must show alongside any number - the limits of the model.
 */
caveats: Array<AppraisalCaveat>,
/**
 * There is an offer and buyers look for this roll. DE's range counts weak
 * rolls too, so a sellable one may go for more than any place in it
 * suggests.
 */
maySellHigher: boolean, };

export type AppraisalCaveat = "no-data" | "band" | "spliced" | "rare" | "skewed";

export type AppraiseRequest = { price: number | null, tier: RivenTier | null,
/**
 * Null reads as a fresh riven.
 */
rerolls: number | null, locked: boolean,
/**
 * Null for a riven the roll guide does not rate.
 */
roll?: RollVerdict, };

export type AuctionStatSign = { url_name: string, positive: boolean, };

export type AvailableTag = { tag: string, count: number, group: TagGroup, };

export type BargainItem = { ask: number, bid: number, median: number, vol: number, low5: number, };

export type BargainKind = "flip" | "cheap";

export type BargainLead = { at: number, kind: BargainKind, ask: number,
/**
 * flip: the bid that would buy it back; cheap: the 90-day median.
 */
resale: number, margin: number, vol: number, };

export type BargainsRequest = {
/**
 * Every `items` entry, in snapshot order.
 */
items: Array<BargainItem>,
/**
 * Defaults to 12.
 */
limit?: number, };

export type BaroPhase = { phase: VisitPhase,
/**
 * Time left in this phase.
 */
windowMs: number | null, };

export type BaroStock = { item: string, slug?: string, unique?: string, ducats?: number, credits?: number, };

export type BaroVerdict = "flip" | "hold" | "thin" | "skip" | "unpriced";

export type Basis = "calendar" | "price";

export type BasketRequest = { rows: Array<BasketRow>,
/**
 * Ducats scrapping every spare part would yield.
 */
scrap_potential: JsNumber, };

export type BasketRow = { verdict: BaroVerdict, ducats: number | null, baseline: number | null, price: number | null, };

export type BatchRequest = {
/**
 * Each item's journal status; a status this build does not know counts
 * as nothing.
 */
statuses: Array<string>, };

export type BestRequest = { scores: Array<number>, cap: number, };

export type Boost = "resource-amount" | "resource-chance" | "affinity" | "credits" | "other";

export type BrowseIndexRequest = {
/**
 * `catalog` entries in snapshot order: lowercased name, slug.
 */
catalog: Array<[string, string]> | null,
/**
 * `items` slugs in snapshot order, each with whether its entry is present.
 */
items: Array<[string, boolean]> | null, };

export type BrowseName = { slug: string, name: string, nameLower: string, };

export type BrowseNames = {
/**
 * One entry per priceable catalog name, for type-ahead search. Search is a
 * sell tool: an un-priceable quest key is noise.
 */
names: Array<BrowseName>,
/**
 * The label of every named catalog slug and every item slug.
 */
labels: Array<[string, string]>, };

export type BuyerBid = { id?: string | null, user_id?: string | null, status?: string | null, quantity?: number | null, per_trade?: number | null,
/**
 * Total price for one complete lot.
 */
platinum?: number | null, };

export type BuyerBookQuote = { orders?: Array<BuyerBid> | null,
/**
 * Whether the account was known, so its own bids are not in `orders`.
 */
own_orders_excluded?: boolean | null, };

export type BuyerCompareError = "invalid" | "unavailable" | "locked" | "stale";

export type BuyerCompareRequest = { quote?: BuyerQuote | null, quantity?: number | null,
/**
 * The listing's per-unit ask.
 */
ask?: number | null,
/**
 * Epoch milliseconds of the comparison and of the book's observation;
 * the page reads both clocks, so the rule never does.
 */
now?: number | null, observed?: number | null, };

export type BuyerComparison = { error: BuyerCompareError, } | BuyerCoverage;

export type BuyerCoverage = { rows: Array<BuyerFill>, covered: number, uncovered: number, value: number,
/**
 * The covered quantity at the listing's ask.
 */
ask_value: number, gap: number, };

export type BuyerFill = {
/**
 * The buyer's position in the quote's `orders`.
 */
order: number, quantity: number, value: number, };

export type BuyerQuote = {
/**
 * Set when the lookup failed.
 */
error?: string | null, buyer_book?: BuyerBookQuote | null, };

export type CalendarHolding = { slug: string, count?: number | null, };

export type CalendarRequest = {
/**
 * The snapshot's `baro`, `calendar`, `set_to_parts`, `de`,
 * `event_rewards` and `surface_provenance`.
 */
market: unknown,
/**
 * The curated announcement feed, already validated by the page's
 * reader.
 */
feed?: unknown,
/**
 * Absent before an inventory is loaded, which is not an empty one.
 */
owned?: Array<CalendarHolding> | null, now: number, };

export type Cause = { "kind": "released", days: number, } | { "kind": "unvaulted", date: string, days: number, } | { "kind": "reprint", until: string, } | { "kind": "relic_reprint", until: string, } | { "kind": "post_vault", days: number, } | { "kind": "year_high", pct: number, high: number, } | { "kind": "vault_soon", date: string, days: number, } | { "kind": "settled" };

export type CompAsk = { owner_status: string | null, created_ms: number | null,
/**
 * The auction's stat slugs, for how many carry a spliced trait.
 */
traits?: Array<string>, };

export type CompsSampleRead = { size: number, dated: number, oldestAskDays: number | null, newestAskDays: number | null,
/**
 * Asks carrying a spliced trait: since Update 44.1 the sample mixes
 * spliced and classic rivens.
 */
spliced: number, status: CompsStatusCounts, };

export type CompsStatusCounts = { online: number, ingame: number, offline: number, unknown: number, };

export type DatedEvent = {
/**
 * Stable across refreshes of the same snapshot, so a selection survives.
 */
id: string, kind: DatedKind,
/**
 * Epoch ms.
 */
from: number,
/**
 * Epoch ms; none for a single moment such as a deadline.
 */
to: number | null, text: DatedText, estimate: boolean, source: DatedSource, sourceUrl?: string,
/**
 * Held slugs this event touches; absent when that cannot be known.
 */
affects?: Array<string>,
/**
 * Absent for kinds that never touch a player's items.
 */
reach?: EventReach,
/**
 * How many relics on sale match no market item, when they are all that
 * `reach` leaves out.
 */
unidentified_relics?: number, stale?: StaleRewards, };

export type DatedKind = "official" | "event" | "baro" | "resurgence" | "vault" | "notice" | "deal" | "nightwave";

export type DatedSource = "worldstate" | "estimate" | "notice" | "official";

export type DatedText = { "kind": "baro", where: string | null, stock: number, } | { "kind": "baro-estimate" } | { "kind": "resurgence", sets: Array<string>, others: number, packs: number | null, } | { "kind": "vault", sets: Array<string>, } | { "kind": "deal", item: string, discount: number | null, price: number | null, } | { "kind": "event",
/**
 * None for one DE left unnamed, listed only when it rewards something held.
 */
title: string | null,
/**
 * Each reward's name once; `count` counts every reward.
 */
rewards: Array<string>, count: number, credits: number, coverage: RewardCoverage, } | { "kind": "alert", rewards: Array<AlertReward>, credits: number | null, } | { "kind": "booster", boost: Boost, factor: number | null, } | { "kind": "nightwave", intermission: boolean, } | { "kind": "official", title: string, note: string | null, type: string, } | { "kind": "given", title: string, detail: string, };

export type DescribeCompsRequest = { comps: Array<CompAsk>, now_ms: number | null, };

export type DiffOwnedRequest = {
/**
 * The last scan's `[key, count]` pairs; `null` when there is none.
 */
previous: Array<[string, JsNumber]> | null, current: Array<[string, JsNumber]>, };

export type DispositionRequest = {
/**
 * `rivens.changes` as published.
 */
changes: unknown,
/**
 * Defaults to 12.
 */
limit?: number, };

export type Distribution = { median: number, avg: number, min: number, max: number, stddev: number,
/**
 * DE's 0-100 relative popularity - see [`LOW_POPULARITY`].
 */
pop: number, };

export type DriftInput = { id: string, slug: string, name: string, platinum: number,
/**
 * Only sell listings are analysed; see [`select_drifted`].
 */
type?: OrderSide | null, m?: DriftMarket | null,
/**
 * Raw snapshot entry, rank and version to resolve `m` from. A version
 * the snapshot does not price leaves `m` empty, and the listing alone.
 */
item?: unknown, rank?: number, subtype?: string | null,
/**
 * Items per trade; `platinum` is one copy's share of the lot.
 */
per_trade?: number | null, };

export type DriftKind = "overpriced" | "underpriced";

export type DriftMarket = { vol?: number | null, low_sell?: number | null, avg?: number | null, median_now?: number | null, median_90d?: number | null, thin_median?: number | null, low5_avg?: number | null, low20_avg?: number | null, };

export type DriftRequest = { orders: Array<DriftInput>, prefs: HealthPrefs,
/**
 * Defaults to [`DRIFT_LIMIT`].
 */
limit?: number, };

export type DriftRow = { id: string, slug: string, name: string,
/**
 * What the listing asks now.
 */
listed: number,
/**
 * What it would be repriced to.
 */
suggested: number,
/**
 * Signed difference, suggested - listed.
 */
delta: number,
/**
 * Magnitude of the move as a fraction of the listed price.
 */
delta_pct: number, kind: DriftKind,
/**
 * The item's sales in 48 hours when it is slow to sell. The suggestion
 * is weak evidence then, so the view says so rather than hiding it.
 */
slow_vol: number | null,
/**
 * The rule's figure sits under `MIN_PLATINUM`, so the suggestion is
 * that minimum rather than the market.
 */
floored: boolean, };

export type DriftShare = { slug: string, name: string, category: string, priorShare: number, currentShare: number, deltaPp: number, };

export type DucatBasket = {
/**
 * Ducats the worthwhile items cost, all together.
 */
needed: number,
/**
 * How many items that is.
 */
count: number,
/**
 * How many of them scrapping every spare part would cover, best value first.
 */
coveredByScrapping: number,
/**
 * What the basket resells for at 90-day baselines.
 */
resale: number, };

export type EmptyKind = "no-market" | "price" | "owned" | "type" | "kept" | "tag" | "vault" | "ducats" | "reserved" | "vol" | "median" | "spares" | "advice";

export type EmptyReason = { kind: EmptyKind, excluded?: number, candidates: number, };

export type EventReach = "scan" | "none" | "hits" | "partial-hits" | "unknown";

export type ExtractRivensRequest = {
/**
 * The inventory's `Upgrades`, as DE wrote it.
 */
upgrades: unknown, };

export type HandoffCandidate = {
/**
 * Absent when the pick has none, which the page reads as `undefined`.
 */
owned?: unknown, score?: unknown,
/**
 * The entry's price fields, as the desktop's scorer reads them.
 */
item: ScoringMarketEntry, };

export type HandoffPick = { at: number, owned: number, score: number,
/**
 * The desktop's stack value for `owned` copies, rounded as `Math.round`
 * does; `null` when the entry has no price.
 */
potential: number | null, };

export type HandoffRequest = {
/**
 * The published picks that name a present market entry, in order.
 */
picks: Array<HandoffCandidate>, };

export type HealthInput = { id: string, slug: string, name: string,
/**
 * The per-unit price of the listing's lot.
 */
platinum: number, quantity: number,
/**
 * Only a sell listing is assessed.
 */
type: OrderSide,
/**
 * Items per trade.
 */
perTrade?: number | null,
/**
 * Snapshot 48-hour volume of the listing's rank, for the slow to sell label;
 * `null` when the snapshot does not describe that rank.
 */
vol?: number | null,
/**
 * Live top-of-book for this listing's tier; `null` = not checked.
 */
live?: LiveBook | null, stats?: HealthStats | null,
/**
 * The native per-order verdict (`holdings::Holdings::orders`), the only
 * source of the quantity kinds; `null` when the listing was not judged.
 */
verdict?: OrderQuantity,
/**
 * Raw snapshot entry the stats and volume of the listing's own version
 * are resolved from.
 */
item?: unknown, rank?: number,
/**
 * The version the listing names: a relic's refinement, a fish's size,
 * blueprint or crafted.
 */
subtype?: string | null, };

export type HealthIssue = { id: string, slug: string, name: string, kind: HealthKind,
/**
 * What the listing says now: the unit price for price kinds, the
 * quantity for quantity kinds.
 */
current: number,
/**
 * What to change it to. `0` on `not-owned` means "delete". Price kinds
 * give the per-unit price of `suggestedLot`.
 */
suggested: number,
/**
 * Price kinds only: the whole-platinum lot price a reprice sends.
 */
suggestedLot?: number,
/**
 * `underpriced` only: the item's sales in 48 hours when it is slow to
 * sell, so the target is not firm.
 */
slowVol?: number,
/**
 * `overpriced` only: the cheapest live ask, skipped as an outlier.
 */
ignoredAsk?: number,
/**
 * `overpriced` only: the rule's target sits under `MIN_PLATINUM` a copy,
 * so the suggestion is that minimum rather than the target.
 */
floored?: boolean,
/**
 * Quantity kinds only: whether a fix may be offered in one click. A
 * verdict the app cannot vouch for, an `over-listed`, a `rank-short`
 * and a `kept-qty` that leaves no copy are advice only.
 */
fixable?: boolean,
/**
 * Quantity kinds only: whether the app can vouch for the verdict. One
 * it cannot is worded as one the player may want to check.
 */
certain?: boolean, };

export type HealthKind = "overpriced" | "underbid" | "underpriced" | "excess-qty" | "not-owned" | "kept-qty" | "over-listed" | "rank-short";

export type HealthPrefs = { rule: PriceRule,
/**
 * Platinum an ask may sit above the rule's target before it is flagged.
 */
tolerance: number,
/**
 * A kind this build does not know mutes nothing.
 */
muted: Array<HealthKind>, };

export type HealthReport = { issues: Array<HealthIssue>, summary: HealthSummary,
/**
 * Whether any sell listing was measured against what the player owns.
 */
ownedChecked: boolean,
/**
 * Ids of the sell listings a live check answered for whose price stayed unjudged:
 * the rule starts from an average or median nobody has for that version.
 * A rule on the lowest ask with nobody else selling is no such gap.
 */
unjudged: Array<string>, };

export type HealthRequest = { orders: Array<HealthInput>, prefs: HealthPrefs, };

export type HealthStats = {
/**
 * A key that is present stands even when it is `null`; only an absent one
 * lets the live asks stand in, on a rank the snapshot does not describe.
 */
low5Avg?: number | null, low20Avg?: number | null, avg48h?: number | null, median90d?: number | null,
/**
 * Today's median, else the 90-day baseline: what the live-ask read
 * judges outliers against.
 */
median?: number | null, };

export type HealthSummary = { overpriced: number, underbid: number, underpriced: number, excessQty: number, notOwned: number, keptQty: number, overListed: number, rankShort: number, total: number, };

export type Identity = "listable" | "set" | "relic" | "not_in_market" | "unpriced_rank" | "unpriced_variant" | "unknown_variant";

export type IdentityRequest = { rows: Array<IdentityRow>, items: { [key in string]: SnapshotTiers }, };

export type IdentityRow = { slug: string, subtype: string | null, rank: number | null, };

export type InterruptedBatch = { pending: number, uncertain: number, done: number,
/**
 * Whether Resume may be offered: unsent work, or an unknown outcome a
 * check of current orders may resolve.
 */
resumable: boolean, };

export type ItemDirection = "given" | "received";

export type ItemShare = { name: string, plat: number, };

export type JsNumber = number | "NaN" | "Infinity" | "-Infinity";

export type LedgerItem = { name: string, qty: number, direction: ItemDirection, };

export type LedgerLine = { "kind": "item", name: string, qty: number, direction: ItemDirection, } | { "kind": "set", slug: string, name: string,
/**
 * Complete copies of the set.
 */
qty: number, direction: ItemDirection, parts: Array<SetLinePart>, };

export type LedgerLinesRequest = { trades: Array<LedgerTrade>, sets: Array<LedgerSet>, };

export type LedgerSet = { slug: string,
/**
 * "Loki Prime Set".
 */
name: string, parts: Array<LedgerSetPart>, };

export type LedgerSetPart = {
/**
 * Every catalog name of the part, lowercase: the log prints WFM's
 * display names, so a case-insensitive exact match is the join.
 */
names: Array<string>,
/**
 * "Neuroptics": what the set calls the part.
 */
component: string,
/**
 * Copies one set takes.
 */
quantity: number, };

export type LedgerSetsRequest = {
/**
 * The snapshot's `catalog`: lowercase display name to slug.
 */
catalog: { [key in string]: string },
/**
 * The snapshot's `set_to_parts`.
 */
set_to_parts: { [key in string]: SetRecipe }, };

export type LedgerSharesRequest = { trade: LedgerTrade, sets: Array<LedgerSet>, };

export type LedgerSinceRequest = {
/**
 * Each trade's time, Unix seconds.
 */
at: Array<number>, days: number, now_secs: number, };

export type LedgerTotals = { sales: number, purchases: number,
/**
 * Plat received on sales.
 */
platIn: number,
/**
 * Plat spent on purchases.
 */
platOut: number, net: number, };

export type LedgerTrade = { kind: TradeKind, plat: number, items: Array<LedgerItem>,
/**
 * The user's correction of how this trade is read, if any.
 */
reading?: TradeReading | null, };

export type ListingPriceRequest = {
/**
 * The ask the price starts from: the clearing price for a new listing,
 * the live ask when it is priced from the book.
 */
ask: number,
/**
 * The player's price rule; `null` matches the ask.
 */
rule?: PriceRule | null,
/**
 * The rule's other bases, for the row's rank.
 */
evidence?: PriceEvidence | null,
/**
 * A Trade Session row: its plan priced it, so the rule does not move it.
 */
session?: boolean,
/**
 * Bulk-tradable: the copies go in lots sized by their price.
 */
bulk?: boolean,
/**
 * The copies the listing holds, which decide a bulk lot; without them
 * one copy a trade.
 */
quantity?: number | null,
/**
 * Raw snapshot entry to resolve the rule's evidence from; present when
 * the page sent the tier instead of precomputed evidence.
 */
item?: unknown,
/**
 * Apply the subtype variant before the rank/evidence selection.
 */
apply_variant?: boolean, subtype?: string, rank?: number, };

export type LiveAskRead = {
/**
 * The cheapest ask worth competing with, or `null` with no asks.
 */
ask: number | null,
/**
 * The cheapest ask, when it was skipped as an outlier.
 */
ignored: number | null, };

export type LiveBook = {
/**
 * The best online asks, cheapest first, the listing's own excluded.
 */
sells?: Array<number | null> | null, low_sell?: number | null, top_buy?: number | null,
/**
 * Set when this lookup failed; the row has no live data.
 */
error?: string | null, };

export type LiveVerdict = "above" | "below-bid" | "ok";

export type MarketTierAnswer = {
/**
 * The selected entry for `row`/`rank`/`unit`, or null when no tier prices
 * it.
 */
entry?: unknown,
/**
 * The evidence object for `evidence` (keys the page would send to a
 * price rule: low5Avg, low20Avg, avg48h, median90d, median).
 */
evidence?: unknown,
/**
 * Whether the subtype is a priced variant on the selected entry.
 */
priced_variant?: boolean,
/**
 * Whether the selection returned the input entry unchanged (the caller's
 * original `m === base` check).
 */
from_base?: boolean, };

export type MarketTierQuery = {
/**
 * `row` (ranked row or priced variant), `order` (the version an order
 * lists, and no other), `rank`, `unit` (bulk-book normalisation), or
 * `evidence` (a price rule's bases plus median).
 */
mode: string,
/**
 * The raw snapshot entry, or `null` when the item is off the market.
 */
item?: unknown, subtype?: string, rank?: number, bulk: boolean,
/**
 * Apply the subtype variant before rank/evidence (the listing review's
 * row entry when the row carries no market entry of its own).
 */
apply_variant: boolean, };

export type MarketTierRequest = { queries: Array<MarketTierQuery>, };

export type MetaDrift = { priorYear: number, currentYear: number,
/**
 * Years between the two snapshots that DE did not publish.
 */
missingYears: Array<number>, gains: Array<DriftShare>, losses: Array<DriftShare>, onlyPrior: Array<OnlyShare>, onlyCurrent: Array<OnlyShare>, categoryChanges: number, categories: Array<string>, };

export type MetaDriftRequest = {
/**
 * `usage_history` as published.
 */
usage_history: unknown, };

export type MissingSetPart = { slug: string, name: string, quantity: number, low_sell: number, };

export type MoverItem = { avg: number | null,
/**
 * As `Number(vol)`.
 */
vol: number | null, median_now: number | null, median_90d: number | null, };

export type Movers = { risers: Array<number>, fallers: Array<number>, };

export type MoversRequest = {
/**
 * The present `items` entries, in snapshot order.
 */
items: Array<MoverItem>,
/**
 * Defaults to 20 trades / 48 h.
 */
min_vol?: number,
/**
 * Defaults to 10p.
 */
min_price?: number,
/**
 * Defaults to 8 a side.
 */
limit?: number, };

export type OnlyShare = { slug: string, name: string, category: string, year: number, share: number, };

export type OrderQuantity = { kind: QuantityKind | null, listed: number,
/**
 * The most the order can list, set with a kind: 0 for `not_owned`.
 */
fits: number | null,
/**
 * Tradeable copies the scan found for it (whole sets for a set); `None`
 * when the scan cannot say.
 */
scanned: number | null,
/**
 * Copies given since the scan that count against it.
 */
given: number,
/**
 * Of `given`, copies the log did not place at its rank or variant.
 */
unsure: number,
/**
 * A kind the app can vouch for: the scan is watched and no trade since
 * moved this item, so a fix may be offered in one click. A kind without
 * it is one the player may want to check.
 */
certain: boolean, };

export type OrderSide = "sell" | "buy";

export type OtherSellers = { items: number, plat: number, };

export type OwnedRiven = {
/**
 * The full /Lotus/Upgrades/Mods/Randomized/... path.
 */
path: string,
/**
 * Weapon /Lotus/... path from the fingerprint; null on veiled rivens.
 */
compat: string | null,
/**
 * WFM weapon slug, resolved via the weapons manifest's `game_ref`.
 */
slug: string | null,
/**
 * WFM weapon display name once resolved.
 */
weaponName: string | null, rerolls: number, lvl: number, pol: string | null, buffs: Array<RivenFingerprintStat>, curses: Array<RivenFingerprintStat>,
/**
 * A challenge instead of stats - the riven is veiled.
 */
veiled: boolean,
/**
 * DE's fingerprint string exactly as scanned. Kept because DE adds riven
 * state (locks, splices) before anyone knows its keys, and the parsed
 * fields above drop what they do not name. Absent on snapshots saved
 * before it was kept.
 */
raw?: string, };

export type PartStock = { slug: string, owned: number,
/**
 * Copies that may be sold.
 */
available: number,
/**
 * The part's market figures, for what a set's parts sell for together.
 */
market?: unknown, };

export type PhaseRequest = {
/**
 * Arrival and departure in epoch ms; `NaN` when unknown.
 */
activation_ms: JsNumber, expiry_ms: JsNumber, now_ms: JsNumber, };

export type PickRow = { sellable: number, patience: boolean,
/**
 * Timing says the price sits near its 90-day low.
 */
hold: boolean, score: number,
/**
 * The calendar advisor's verdict; `null` when it has none.
 */
advice?: Advice, };

export type PicksRequest = { rows: Array<PickRow>,
/**
 * Defaults to [`sell_priority::MAX_PICKS`].
 */
cap?: number, };

export type Placement = "below-observed" | "bottom" | "middle" | "upper" | "above-observed";

export type PlanProblem = "nothing-selected" | "too-many-items" | "price" | "under-reference" | "lot-total" | "quantity" | "over-sellable" | "below-listed" | "lot" | "rank" | "components-over" | "over-budget" | "over-allowance";

export type PlanRequest = { rows: Array<PlanRow>,
/**
 * Set on a Trade Session review.
 */
session?: SessionLimits | null, };

export type PlanRow = { include: boolean,
/**
 * The per-copy price.
 */
platinum: number, quantity: number,
/**
 * Copies the row may list.
 */
sellable: number,
/**
 * A Trade Session row's units per trade.
 */
per_trade: number, bulk: boolean,
/**
 * A Trade Session row, sent in its own lot.
 */
session: boolean, slug: string,
/**
 * A set row's parts and how many of each it takes.
 */
components?: { [key in string]: number } | null,
/**
 * The copies of each part (or of the row's own item) the session can use.
 */
component_limits?: { [key in string]: number } | null,
/**
 * The snapshot's clearing price for the row.
 */
clearing_price?: number | null,
/**
 * The average of its five cheapest asks; `0` when the snapshot has none.
 */
low5_avg?: number | null,
/**
 * How many asks that book holds, at the row's own rank or size; absent
 * when the snapshot does not say.
 */
sells?: number | null,
/**
 * The rank the copies are listed at.
 */
rank: number,
/**
 * warframe.market's top rank for the item; `null` when it is not listed
 * by rank or the snapshot does not say.
 */
max_rank?: number | null,
/**
 * Copies on the open order the row replaces. A Trade Session's offer
 * leaves them out, so its row keeps them and adds its own on top.
 */
listed: number, };

export type PlayersSample = {
/**
 * Within [`MAX_PLAYERS_WEEKS`]; false when the age cannot be told.
 */
recent: boolean,
/**
 * Under [`FEW_SELLERS`].
 */
few: boolean, };

export type PlayersSampleRequest = {
/**
 * ISO week, such as `2026-W47`.
 */
week: string, sellers: number, now_ms: number | null, };

export type PriceAnchor = "suggested" | "average" | "median-90d";

export type PriceBasis = "lowest-ask" | "low5-avg" | "low20-avg" | "avg-48h" | "median-90d";

export type PriceEvidence = {
/**
 * Lowest other online ask (own order excluded), or the troll-clamped
 * clearing price when no live check has run.
 */
lowestAsk?: number | null, low5Avg?: number | null,
/**
 * Snapshot only: a live check returns at most five asks.
 */
low20Avg?: number | null, avg48h?: number | null, median90d?: number | null, };

export type PriceOff = { anchor: PriceAnchor, reference: number,
/**
 * The band, in percent, for the message.
 */
percent: number,
/**
 * How far the price is from the reference, in signed whole percent
 * (negative under it), for a short marker beside the price. Rounded
 * away from the band, so a price just past it never reads as the band
 * itself ("30%") while the message says "more than 30%". Set where the
 * marker is shown: on a Trade Session row.
 */
off?: number, };

export type PriceRule = {
/**
 * `None` for a basis this build does not know, which prices nothing.
 */
basis: PriceBasis, offset: number, };

export type PriceRuleRequest = { rule: PriceRule, evidence: PriceEvidence, };

export type QuantityKind = "not_owned" | "excess" | "kept" | "over_listed" | "rank_short";

export type RankedStock = {
/**
 * The row's position in the request.
 */
index: number,
/**
 * The market slug the row priced by, empty when it has none.
 */
slug: string, price: number | null, plat_per_ducat: number | null, };

export type ReadOrder = { slug: string, rank: number | null, subtype: string | null, quantity: number, per_trade: number | null, visible: boolean, };

export type ReadRivensRequest = {
/**
 * The stored list, unchecked.
 */
rivens: unknown, };

export type RefreshRequest = { candidates: Array<SessionCandidate>,
/**
 * The session's copies, by slug, as `trade_session_state` counted them.
 */
copies: { [key in string]: SessionCopies },
/**
 * The account's sell orders the review just read.
 */
orders: Array<ReadOrder>, };

export type RelicSale = {
/**
 * The row says to sell it intact.
 */
sells: boolean,
/**
 * Its own sales in 48 hours; `None` when the snapshot does not say.
 */
sell_vol: number | null, stack_value: number, epp_owned: number,
/**
 * The player cracks it unrefined whatever the advice, so it counts as
 * the plain crack.
 */
crack_anyway: boolean, };

export type RelicStack = { stack_value: number, epp_owned: number,
/**
 * The player cracks it unrefined whatever the advice, so it counts as
 * the plain crack.
 */
crack_anyway: boolean, };

export type RelicTotals = {
/**
 * What following every row brings, without the sales that may not happen.
 */
expected: number,
/**
 * The relics to sell intact that hardly anybody buys, at what their rows
 * count: plat the player gets only if a buyer turns up.
 */
if_sold: number, };

export type RerollRead = {
/**
 * Kuva this spin costs.
 */
kuva: number,
/**
 * The weapon's median trade.
 */
median: number,
/**
 * Whether the offer is above that median. A fact about two published
 * numbers, not a forecast.
 */
aboveMedian: boolean, };

export type ResolveRivensRequest = { rivens: Array<RivenCompat>,
/**
 * Each manifest weapon's `game_ref`, in manifest order.
 */
game_refs: Array<string | null>, };

export type ReviewPlan = { selected: number,
/**
 * The selected rows' price times quantity; a Trade Session row counts
 * only the copies it adds to its order.
 */
total: number,
/**
 * Each row's share of `total`, in row order, whether or not it is
 * selected, so a row's subtotal sums to the total.
 */
subtotals: Array<number>,
/**
 * A Trade Session's new trades, or `null` when a lot does not fit (and
 * on any other review).
 */
trades: number | null,
/**
 * The rest of a Trade Session's trades: those of the copies its rows
 * already list, which today's trades left also count. `null` as
 * `trades` is.
 */
listed_trades: number | null,
/**
 * Each row's units per trade as sent: the session's lot, or the lot a
 * bulk listing divides into; one otherwise.
 */
lots: Array<number>,
/**
 * Each row's own problems; empty for a row left out.
 */
row_problems: Array<Array<PlanProblem>>,
/**
 * Each row's bounds, in row order.
 */
bounds: Array<RowBounds>,
/**
 * Every problem, once each, in this order; empty when Send can go.
 */
problems: Array<PlanProblem>, };

export type RewardCoverage = "complete" | "partial" | "unknown";

export type RivenAttributeRef = { game_ref?: string, slug?: string, name?: string, };

export type RivenCompat = { compat: string | null, veiled: boolean, };

export type RivenFingerprintStat = { tag: string, value: number, };

export type RivenRow = { stats: Array<RivenStatRead>, splices: Array<SpliceChoice>, filter: RivenStatFilterPlan | null, unread: Array<string>,
/**
 * The roll guide's verdict; None for a veiled riven or an unresolved weapon.
 */
roll: RollCheck | null, };

export type RivenRowInput = { buffs: Array<RivenStatTag>, curses: Array<RivenStatTag>, raw?: string, veiled: boolean,
/**
 * The weapon's WFM `riven_type`, which picks the splice recipes.
 */
riven_type?: string,
/**
 * The weapon's WFM slug, which picks the roll guide entry.
 */
weapon?: string, };

export type RivenRowsRequest = { attributes: Array<RivenAttributeRef>, rivens: Array<RivenRowInput>, };

export type RivenSimilarityRequest = { attributes: Array<RivenAttributeRef>, buffs: Array<RivenStatTag>, curses: Array<RivenStatTag>,
/**
 * Each auction's stats.
 */
auctions: Array<Array<AuctionStatSign>>, };

export type RivenStatFilter = { positive: Array<string>, negative: Array<string>, };

export type RivenStatFilterPlan = { filter: RivenStatFilter,
/**
 * False when a positive stat could not be resolved to a WFM slug, so the
 * filter is broader than the riven.
 */
complete: boolean, };

export type RivenStatRead = { tag: string, slug: string | null, positive: boolean, name: string | null, spliced: boolean, };

export type RivenStatTag = { tag: string, };

export type RivenTier = { avg: number, median: number, min: number, max: number, stddev: number, pop: number, };

export type RollCheck = { "kind": "read" } & RollRead | { "kind": "no_guide" } | { "kind": "unknown_stat" };

export type RollRead = { verdict: RollVerdict,
/**
 * The build's required stats, then the pool its other wanted stats come from.
 */
need: Array<string>, pick: Array<string>,
/**
 * Positives the build does not want.
 */
dead: Array<string>,
/**
 * Required stats the riven lacks.
 */
missing: Array<string>,
/**
 * The negative, when the guide does not call it harmless on this weapon.
 */
hurts: string | null,
/**
 * The negative, when the guide calls it harmless.
 */
harmless: string | null,
/**
 * The guide's note for the weapon, in English: build-specific caveats.
 */
note: string | null,
/**
 * Who wrote the entry and the game update it was last checked against.
 */
source: string, checked: string, };

export type RollVerdict = "sellable" | "almost" | "weak";

export type RowAdvice = {
/**
 * `None` is a note without an order: a Resurgence reprint while the
 * price holds, or a price falling on heavy selling.
 */
act: Act | null, basis: Basis,
/**
 * The calendar decided against selling, and the price alone would say
 * sell now.
 */
overruled: boolean, };

export type RowBounds = {
/**
 * The price the send checks the row's against, in whole platinum; sent
 * with the item. `null` when the snapshot has none.
 */
reference: number | null,
/**
 * The lowest price the send takes: the minimum listing price, or a third
 * of `reference` when that is higher.
 */
min_price: number,
/**
 * The highest per-copy price the row's lot allows.
 */
max_price: number,
/**
 * The copies the row may list; `null` when not known.
 */
max_quantity: number | null,
/**
 * The most units one trade of the item moves.
 */
max_lot: number,
/**
 * The item's top rank; `null` when it is not known.
 */
max_rank: number | null, };

export type RowVerdict = {
/**
 * The price is further than the band from the suggestion, or, on a row
 * with no rule of its own, from the 48-hour average; `null` otherwise.
 */
price_off: PriceOff | null,
/**
 * The cheapest seller's ask, when the price sits far enough under it for
 * My orders to call a listing underpriced; `null` otherwise. The
 * suggestion follows what an item has sold for, so it can be the lowest
 * price on offer by a distance, and only the player can say whether to
 * ask for more. It never refuses the send.
 */
under_ask: UnderAsk | null,
/**
 * The lowest ask to match, when the price sits above it in a crowded
 * book: buyers take the cheapest of 20 near-equal sellers. `null` while
 * `under_ask` says the opposite, which a rule that asks for more than the
 * lowest ask can bring about.
 */
crowd_ask: number | null,
/**
 * The live asks as read: the one worth competing with, and a skipped
 * troll undercut. `null` before a check or when it failed.
 */
ask: LiveAskRead | null,
/**
 * What "Use live" sets: the rule applied to the live ask (the clearing
 * price for a Trade Session row), never under the minimum listing price.
 */
live_price: number | null, live: LiveVerdict | null, };

export type ScoringMarketEntry = { vol: number | null, low_sell: number | null, avg: number | null, median_now: number | null, median_90d: number | null, thin_median: number | null, low5_avg: number | null, ducats: number | null, donch_top_90d: number | null, donch_bot_90d: number | null, top_buy: number | null, medians_7d: Array<number>, vol_28d: number | null, };

export type SearchRequest = {
/**
 * The query as the page's `trim().toLowerCase()` left it.
 */
query: string, limit: number,
/**
 * The index names that have a market entry: lowercased name, and `vol`
 * as `Number(vol)`.
 */
names: Array<[string, number | null]>, };

export type SellFilterFact = { sellable: JsNumber, sell_score: JsNumber, timing: Timing, ducats: JsNumber | null, plat_per_100d: JsNumber | null, delta_90d_pct: JsNumber | null, };

export type SellFilterRow = { name: string, count: JsNumber, type: string | null,
/**
 * `null` is no individual copy at all, which always shows.
 */
kept_lvl: JsNumber | null, leveled: JsNumber, subtype: string | null, avg: JsNumber, low_sell: JsNumber, top_buy: JsNumber, ratio: JsNumber, vol: JsNumber,
/**
 * With `median_90d` and `thin_median`, what the clearing price checks the
 * ask against. Absent reads as no figure.
 */
median_now?: JsNumber, median_90d: JsNumber, thin_median?: JsNumber, low5_avg: JsNumber, ducats: JsNumber | null,
/**
 * Indices into the request's `tags`.
 */
tags: Array<number>, vault: string | null, advice: Advice | null,
/**
 * What decided `advice`; absent with it.
 */
cause?: Cause,
/**
 * Absent when the native scorer has not answered for the row.
 */
fact?: SellFilterFact,
/**
 * The protected allocation capping the fact's quantity; absent is uncapped.
 */
allocation?: JsNumber,
/**
 * No allocation places the row's copies, so its priority and values are
 * unknown, not the 0 the empty allocation would make them.
 */
quantity_unknown?: boolean, };

export type SellFilters = { min_price: JsNumber, min_owned: JsNumber, type_filter: string, hide_at_lvl: JsNumber, active_tags: Array<string>, vault_only: boolean, ducats_only: boolean, min_vol: JsNumber, min_median: JsNumber,
/**
 * Any of these row types; empty restricts nothing.
 */
types_any: Array<string>, spares_only: boolean,
/**
 * Only rows the advisor has a verdict for whose Advice cell says
 * something.
 */
advice_only: boolean, };

export type SellResult = { index: number, sellable: number, potential_plat: number, raw_value: number, timing: Timing, advice: RowAdvice | null,
/**
 * The row's priority, stack value and raw value are unknown: the page
 * shows them as missing and every sort on them puts the row last.
 */
quantity_unknown: boolean, };

export type SellResultsQuery = {
/**
 * An id from `sell_rows_put`.
 */
rows: number, filters: SellFilters, sort: SellSort,
/**
 * Each row's change in count since the previous scan, by its index in the
 * set; a missing one is 0.
 */
deltas: Array<number>, };

export type SellRowSet = { tags: Array<string>, rows: Array<SellFilterRow>, };

export type SellRowsQuery = {
/**
 * An id from `sell_rows_put`.
 */
rows: number, filters: SellFilters, };

export type SellSort = { key: SellSortKey, descending: boolean, };

export type SellSortKey = "name" | "owned" | "delta" | "sell_score" | "avg_price" | "low_sell" | "top_buy" | "delta_90d_pct" | "volume_48h" | "ratio" | "advice" | "ducats" | "plat_per_100d" | "raw_value" | "potential_plat";

export type SessionBudget = { budget: number | null,
/**
 * The most trades one batch may plan: today's trades left, up to
 * `MAX_PLAN_ITEMS`; 0 when the allowance is unknown.
 */
cap: number, last_positive: number, initialized: boolean, };

export type SessionBudgetRequest = {
/**
 * The budget field; null when empty.
 */
budget: JsNumber | null,
/**
 * The last budget above 0, which a field left at 0 returns to.
 */
last_positive: JsNumber | null,
/**
 * Trades left today; null (or not finite) is unknown.
 */
remaining: JsNumber | null,
/**
 * Whether the field has had its default yet.
 */
initialized: boolean, };

export type SessionCandidate = { key: string, slug: string, name: string, owned: number, sellable: number, leveled: number, subtype?: string, type: string, hold: boolean, bulk: boolean, supported?: boolean, market: unknown, components?: { [key in string]: number },
/**
 * Copies on the item's own live order. A send replaces that order, so
 * its row starts from them and `sellable` adds to them. 0 when nothing
 * is listed or the orders are unread.
 */
listed?: number,
/**
 * The copies one trade of that order moves; 0 when nothing is listed.
 */
listed_per_trade?: number,
/**
 * The most copies the item's own order can list: the copies the scan
 * holds that can trade, or for a set what its parts make once kept
 * copies and other listings are set aside. Null when the orders are
 * unread.
 */
holds?: number,
/**
 * The verdict on the item's own live order (`holdings::Holdings::orders`)
 * when it has a kind: an order My orders flags, sure or not, is left
 * for the player to fix there.
 */
verdict?: OrderQuantity,
/**
 * Whether that order is hidden. Nobody can buy from a hidden order, so
 * it takes no trades today, and the plan leaves its item out: a send
 * keeps it hidden.
 */
listed_hidden?: boolean,
/**
 * Whether the item waits in an interrupted batch. That batch is still
 * to be resumed or discarded, and listing the item again beside it
 * would send it twice.
 */
waiting?: boolean, };

export type SessionCopies = {
/**
 * Copies a send may add to the item's own order; for a set, the whole
 * sets its parts' free copies make. Null when the orders are unread.
 */
free: number | null,
/**
 * Owned less what the keep rules hold, listed copies included: all a
 * plan can go on while the orders are unread.
 */
estimated: number,
/**
 * Copies on the item's own order. Null when the orders are unread.
 */
listed: number | null,
/**
 * The copies one trade of that order moves; null when nothing is listed.
 */
listed_per_trade: number | null,
/**
 * That order's price per copy, when one is listed: WFM prices a lot,
 * so a lot of 6 at 48p lists each copy at 8p.
 */
listed_platinum?: number,
/**
 * The most the item's own order can list (see
 * [`SessionCandidate::holds`]). Null when the orders are unread.
 */
holds: number | null,
/**
 * The verdict on the item's own order when it has a kind (see
 * [`SessionCandidate::verdict`]).
 */
verdict?: OrderQuantity,
/**
 * Whether that order is hidden.
 */
hidden: boolean,
/**
 * The most copies a Trade Session send may list of the item: its free
 * copies and the ones its order already lists, or the estimate while
 * the orders are unread, which is what the planner went on then. The
 * send check caps with it, and the review caps each row with it.
 */
cap: number, };

export type SessionExclusion = { name: string, reason: string, };

export type SessionLimits = {
/**
 * Trades the game allows today; `null` when not known.
 */
remaining?: number | null,
/**
 * The trades the session was planned for.
 */
budget: number, };

export type SessionMarket = { vol?: number | null, avg?: number | null, median_now?: number | null, median_90d?: number | null, thin_median?: number | null, };

export type SessionMode = "fast" | "per-trade" | "clear" | "max";

export type SessionPlan = { rows: Array<SessionRow>,
/**
 * New trades: the trades the rows' added copies take.
 */
trades: number,
/**
 * The rest of the rows' trades, for the copies already listed on them.
 */
listed_trades: number,
/**
 * Live listings that are on no row: they reserve nothing, but may also
 * use trades today. Null when the orders are unread.
 */
other_listings: number | null,
/**
 * What the added copies ask.
 */
total: number, excluded: Array<SessionExclusion>, target: number | null, shortfall: number | null, };

export type SessionRequest = { candidates: Array<SessionCandidate>, mode: SessionMode,
/**
 * The trades this batch may add: new trades only.
 */
budget: number, target: number | null,
/**
 * Today's trades left, which new trades and the trades of copies
 * already listed on the plan's rows share. Null when unknown: the
 * budget then caps both.
 */
remaining?: number,
/**
 * The account's live sell orders; null when unread.
 */
listings?: number, };

export type SessionRow = { component_limits: { [key in string]: number }, quantity: number, per_trade: number, platinum: number, trades: number, reason: string, bid: number | null,
/**
 * The listing review's caution, when the row's price is more than the
 * band off the 48h average, under or over it (over it only when some
 * seller asks no more than that price). The row lists at the
 * market's price either way and says so before the review does; the
 * player decides.
 */
price_off?: PriceOff, key: string, slug: string, name: string, owned: number, sellable: number, leveled: number, subtype?: string, type: string, hold: boolean, bulk: boolean, supported?: boolean, market: unknown, components?: { [key in string]: number },
/**
 * Copies on the item's own live order. A send replaces that order, so
 * its row starts from them and `sellable` adds to them. 0 when nothing
 * is listed or the orders are unread.
 */
listed?: number,
/**
 * The copies one trade of that order moves; 0 when nothing is listed.
 */
listed_per_trade?: number,
/**
 * The most copies the item's own order can list: the copies the scan
 * holds that can trade, or for a set what its parts make once kept
 * copies and other listings are set aside. Null when the orders are
 * unread.
 */
holds?: number,
/**
 * The verdict on the item's own live order (`holdings::Holdings::orders`)
 * when it has a kind: an order My orders flags, sure or not, is left
 * for the player to fix there.
 */
verdict?: OrderQuantity,
/**
 * Whether that order is hidden. Nobody can buy from a hidden order, so
 * it takes no trades today, and the plan leaves its item out: a send
 * keeps it hidden.
 */
listed_hidden?: boolean,
/**
 * Whether the item waits in an interrupted batch. That batch is still
 * to be resumed or discarded, and listing the item again beside it
 * would send it twice.
 */
waiting?: boolean, };

export type SetAdviceQuery = {
/**
 * `null` where the calendar has nothing on the set.
 */
verdict: Verdict | null,
/**
 * `null` where the snapshot has no price for the set.
 */
market: ScoringMarketEntry | null, };

export type SetAllocation = {
/**
 * Every set whose parts are all held, in slug order (see [`allocate_sets`]).
 */
sets: Array<AllocatedSet>,
/**
 * Each part's available copies once the sets took theirs.
 */
available: { [key in string]: number },
/**
 * The copies of each part the sets took.
 */
in_sets: { [key in string]: number }, };

export type SetLinePart = { component: string, qty: number, };

export type SetPickAction = "complete_set" | "sell_sets" | "list_parts" | "list_spares" | "wait";

export type SetPickAnswer = { set_slug: string, action: SetPickAction,
/**
 * Sell says to wait on all the row lists, or on the set it completes.
 */
waits: boolean,
/**
 * What the row says to list is worth; everything it holds when it says
 * to wait; the gain of completing a set.
 */
plat: number,
/**
 * The parts' share of `plat`.
 */
parts_plat: number,
/**
 * Sales in 48h of the slowest part the row lists; absent on a row that
 * sells or completes sets, which shows the set's.
 */
sell_vol?: number,
/**
 * That part, when the row lists more than one: the others sell at least
 * as fast.
 */
slowest_part?: string, };

export type SetPickPart = { slug: string, count: number, act: Act | null, };

export type SetPickRequest = { reco: SetReco,
/**
 * Sell's answer on the set, for a row that sells or completes sets.
 */
set_act: Act | null, parts: Array<SetPickPart>, };

export type SetPicks = {
/**
 * Most valuable first, the rows that wait after the rest.
 */
rows: Array<SetPickAnswer>,
/**
 * What the rows say to list now, together: no set to complete, nothing
 * that waits.
 */
to_list: number, };

export type SetRecipe = { name: string, parts: Array<SetRecipePart>, };

export type SetRecipePart = { slug: string, component_name: string, quantity?: number, };

export type SetReco = { kind: SetRecoKind, set_slug: string, set_name: string,
/**
 * What one set would sell for: its clearing price, as Sell values it.
 */
set_price?: number, set_top_buy?: number, set_vol?: number, parts: Array<SetRecoPart>,
/**
 * What the owned parts would sell for on their own, at their clearing
 * prices.
 */
parts_price?: number, missing?: Array<MissingSetPart>,
/**
 * What buying the missing parts costs: their lowest asks.
 */
missing_cost?: number, instant_uplift?: number, extras?: number, extras_plat?: number,
/**
 * Whole sets the owned parts make, on a row whose parts make one.
 */
sets?: number,
/**
 * The set-or-parts answer ([`sells_as_set`]) on a row whose parts make
 * a whole set: true sells those sets, false sells every part. Absent
 * when a price is unknown, and then the parts are sold as parts.
 */
set_wins?: boolean,
/**
 * The part copies the row lists as parts: the spares past the sets it
 * sells, or every copy when the parts sell better.
 */
spares?: Array<SpareCopies>,
/**
 * What the row is worth at clearing prices: the uplift over the owned
 * parts for a set to complete, otherwise what its sets and spares sell
 * for.
 */
net_plat: number, };

export type SetRecoKind = "near-complete" | "complete-with-extras" | "extras";

export type SetRecoPart = { slug: string, name: string, count: number, required: number, low_sell: number, };

export type SetToAllocate = { slug: string,
/**
 * Part slug to the copies one set needs.
 */
parts: { [key in string]: number },
/**
 * Whether the set may take copies from its parts. Sell gives them only
 * to a set that sells better than its parts.
 */
takes_copies: boolean,
/**
 * The set's market figures, for its set-or-parts answer
 * ([`AllocatedSet::set_wins`]).
 */
market?: unknown, };

export type SetVerdict = { wins: boolean,
/**
 * How far the set is ahead of its parts (negative when behind), to the
 * hundredth of a plat.
 */
lead: number,
/**
 * The lead the rule asks for, to the hundredth: the greater of
 * `edge_flat` and `edge_share` of the parts.
 */
edge_needed: number, edge_flat: number, edge_share: number, lead_ok: boolean,
/**
 * The set volume the rule asks for, in sales per 48h.
 */
volume_needed: number, volume_ok: boolean, };

export type SetVsPartsRequest = { set_price: number, parts_total: number, set_volume: number, };

export type SnapshotTiers = { subtypes: Array<string>, ranked: unknown, };

export type SpareCopies = { slug: string, name: string, count: number,
/**
 * What one copy would sell for: its clearing price.
 */
price: number,
/**
 * Its sales in 48h.
 */
vol: number, };

export type SpliceChoice = { recipe: SpliceRecipe,
/**
 * The ingredients as they sit on the riven, in recipe order: indexes into
 * the row's stats.
 */
consumed: [number, number],
/**
 * DE: "if one of the consumed traits was a negative bonus, the random
 * trait will also be a negative".
 */
randomIsNegative: boolean, };

export type SpliceRecipe = { result: string,
/**
 * DE's name for the spliced trait, for when the snapshot's manifest
 * predates it.
 */
name: string, ingredients: [string, string], scope: SpliceScope, };

export type SpliceScope = "ranged" | "melee" | "all";

export type StaleRewards = {
/**
 * Whole days since DE's list was read; none when that is unknown.
 */
days: number | null, };

export type StockRankRequest = { stock: Array<BaroStock>,
/**
 * The snapshot's `items` and `catalog`, as the board reads them.
 */
market: unknown, };

export type SurfaceAge = { "kind": "unknown" } | { "kind": "stale", "stamp": string };

export type SurfaceStampRequest = {
/**
 * `surface_provenance[key]`, or null.
 */
provenance: unknown,
/**
 * `surface_fetched_at[key]`, read when the provenance has no usable time.
 */
surface_fetched_at: unknown,
/**
 * The surface's own key is in the snapshot.
 */
present: boolean,
/**
 * None when the clock is unreadable; an unreadable clock cannot vouch
 * for a stamp, so a stamp is then shown as stale.
 */
now_ms: number | null, };

export type TagGroup = "type" | "slot" | "rarity" | "era" | "companion" | "name";

export type TierFacts = { tags: Array<string>,
/**
 * The variants the snapshot prices apart.
 */
subtypes: Array<string>, };

export type Timing = "hold" | "drop" | "peak" | "neutral";

export type TopSellers = {
/**
 * How many of the ranked sellers to show.
 */
top: number, other: OtherSellers | null, };

export type TopSellersRequest = {
/**
 * The ranked sellers' plat, best first.
 */
plats: Array<number>, count: number, };

export type TopTagsRequest = {
/**
 * `[tag, count]`, most common first.
 */
available: Array<[string, number]>,
/**
 * Defaults to [`tags::TOP_TAGS`].
 */
limit?: JsNumber, };

export type TradeKind = "sale" | "purchase" | "trade";

export type TradeReading = {
/**
 * Show complete sets as the parts the log named.
 */
as_parts: boolean,
/**
 * Plat per item given in a sale, by the item's name as the ledger shows
 * it, in place of the split by quantity. Adds up to the trade's plat.
 */
shares?: { [key in string]: number } | null,
/**
 * Left out of the totals, the weekly chart and top sellers.
 */
hidden: boolean, };

export type TradeSplit = {
/**
 * Rows before this index fit today.
 */
cut: number, used: number, laterTrades: number, };

export type TradeSplitRequest = {
/**
 * Each row's trades, best row first.
 */
trades: Array<JsNumber>,
/**
 * Trades left today; `null` (or not finite) is unknown.
 */
remaining: JsNumber | null, };

export type Unavailable = "no-data";

export type UnderAsk = { ask: number,
/**
 * The figure the row shows as its average; `null` when it has none.
 */
sold: number | null,
/**
 * What `sold` is: the 48-hour average or the 90-day median.
 */
anchor: PriceAnchor, };

export type VaultedRequest = {
/**
 * `vault_status` in snapshot order.
 */
rows: Array<VaultedRow>,
/**
 * Defaults to 12.
 */
limit?: number, };

export type VaultedRow = {
/**
 * The `vault_status` value when it is a string.
 */
status: string | null,
/**
 * The entry's `avg` as a number; `null` without an entry.
 */
avg: number | null, };

export type Verdict = { advice: Advice, cause: Cause, reasons: Array<string>, };

export type VerdictRequest = { rows: Array<VerdictRow>,
/**
 * The player's price rule; `null` matches the lowest ask.
 */
rule?: PriceRule | null,
/**
 * Platinum a price may sit above the rule's target before it is flagged.
 */
tolerance: number, };

export type VerdictRow = {
/**
 * The per-copy price the row would list at.
 */
platinum: number,
/**
 * The price the review suggested when it opened: what the rule produced.
 */
prefill: number,
/**
 * The 48-hour average, or the 90-day median when `vol` is 0; `0` when
 * unknown.
 */
avg: number,
/**
 * The 48-hour volume of the entry `avg` comes from (its rank or size):
 * 0 means `avg` is the 90-day median.
 */
vol?: number | null,
/**
 * The clearing price the suggestion was worked out from.
 */
clearing_price: number,
/**
 * The snapshot's lowest ask at the row's rank or size, compared with until
 * a live check answers.
 */
low_sell: number,
/**
 * The snapshot figures of the row's rank the rule can start from.
 */
evidence?: PriceEvidence | null,
/**
 * What the live-ask read judges a troll undercut against.
 */
median?: number | null,
/**
 * The asks in the snapshot's book at the row's rank or size.
 */
sells?: number | null,
/**
 * The row's live check; `null` before one.
 */
live?: LiveBook | null,
/**
 * A Trade Session row: its plan priced it, so the rule does not move it.
 */
session?: boolean,
/**
 * A Trade Session row's snapshot figures: its plan priced it from the
 * clearing price, so a live ask re-prices it the same way.
 */
session_market?: SessionMarket | null,
/**
 * The copies the row would list.
 */
quantity: number,
/**
 * Bulk-tradable: the copies go in lots sized by their price.
 */
bulk?: boolean,
/**
 * Raw snapshot entry to resolve `evidence`, `median` and `sells` from.
 */
item?: unknown, apply_variant?: boolean, subtype?: string, rank?: number, };

export type VisitPhase = "here" | "incoming" | "unknown";

export type WebRequest = { "op": "select_picks", "input": PicksRequest } | { "op": "best_by_score", "input": BestRequest } | { "op": "browse_index", "input": BrowseIndexRequest } | { "op": "slug_name", "input": string } | { "op": "search_items", "input": SearchRequest } | { "op": "top_movers", "input": MoversRequest } | { "op": "vaulted_top", "input": VaultedRequest } | { "op": "disposition_changes", "input": DispositionRequest } | { "op": "handoff_sample", "input": HandoffRequest } | { "op": "find_bargains", "input": BargainsRequest } | { "op": "meta_drift", "input": MetaDriftRequest } | { "op": "surface_age", "input": SurfaceStampRequest } | { "op": "set_verdict", "input": SetVsPartsRequest } | { "op": "allocate_sets", "input": AllocateSetsRequest } | { "op": "set_picks", "input": Array<SetPickRequest> } | { "op": "relic_totals", "input": Array<RelicSale> } | { "op": "rank_relic_stacks", "input": Array<RelicStack> } | { "op": "year_views", "input": YearViewsRequest } | { "op": "row_identities", "input": IdentityRequest } | { "op": "market_tiers", "input": MarketTierRequest } | { "op": "untiered_history", "input": Array<TierFacts> } | { "op": "price_from_rule", "input": PriceRuleRequest } | { "op": "listing_price", "input": ListingPriceRequest } | { "op": "review_verdicts", "input": VerdictRequest } | { "op": "review_plan", "input": PlanRequest } | { "op": "assess_listings", "input": HealthRequest } | { "op": "select_drifted", "input": DriftRequest } | { "op": "interrupted_batch", "input": BatchRequest } | { "op": "compare_buyers", "input": BuyerCompareRequest } | { "op": "calendar_events", "input": CalendarRequest } | { "op": "sell_rows_put", "input": SellRowSet } | { "op": "sell_rows_drop", "input": number } | { "op": "sell_results", "input": SellResultsQuery } | { "op": "set_advice", "input": SetAdviceQuery } | { "op": "sell_tags", "input": SellRowsQuery } | { "op": "sell_empty_reason", "input": SellRowsQuery } | { "op": "tag_groups", "input": Array<string> } | { "op": "top_tags", "input": TopTagsRequest } | { "op": "split_by_trades", "input": TradeSplitRequest } | { "op": "select_session", "input": SessionRequest } | { "op": "refresh_candidates", "input": RefreshRequest } | { "op": "session_budget", "input": SessionBudgetRequest } | { "op": "ledger_totals", "input": Array<LedgerTrade> } | { "op": "ledger_since", "input": LedgerSinceRequest } | { "op": "ledger_sets", "input": LedgerSetsRequest } | { "op": "ledger_shares", "input": LedgerSharesRequest } | { "op": "ledger_lines", "input": LedgerLinesRequest } | { "op": "top_sellers", "input": TopSellersRequest } | { "op": "median_week", "input": Array<WeekPlat> } | { "op": "ducat_basket", "input": BasketRequest } | { "op": "baro_phase", "input": PhaseRequest } | { "op": "baro_stock_rank", "input": StockRankRequest } | { "op": "diff_owned", "input": DiffOwnedRequest } | { "op": "extract_rivens", "input": ExtractRivensRequest } | { "op": "read_rivens", "input": ReadRivensRequest } | { "op": "resolve_rivens", "input": ResolveRivensRequest } | { "op": "riven_rows", "input": RivenRowsRequest } | { "op": "riven_similarity", "input": RivenSimilarityRequest } | { "op": "spliced_traits", "input": null } | { "op": "appraise_riven", "input": AppraiseRequest } | { "op": "describe_riven_comps", "input": DescribeCompsRequest } | { "op": "riven_players_sample", "input": PlayersSampleRequest };

export type WebResponse = { "op": "select_picks", "result": Array<number> } | { "op": "best_by_score", "result": Array<number> } | { "op": "browse_index", "result": BrowseNames } | { "op": "slug_name", "result": string } | { "op": "search_items", "result": Array<number> } | { "op": "top_movers", "result": Movers } | { "op": "vaulted_top", "result": Array<number> } | { "op": "disposition_changes", "result": Array<number> } | { "op": "handoff_sample", "result": Array<HandoffPick> } | { "op": "find_bargains", "result": Array<BargainLead> } | { "op": "meta_drift", "result": MetaDrift | null } | { "op": "surface_age", "result": SurfaceAge | null } | { "op": "set_verdict", "result": SetVerdict } | { "op": "allocate_sets", "result": SetAllocation } | { "op": "set_picks", "result": SetPicks } | { "op": "relic_totals", "result": RelicTotals } | { "op": "rank_relic_stacks", "result": Array<number> } | { "op": "year_views", "result": Array<YearView> } | { "op": "row_identities", "result": Array<Identity> } | { "op": "market_tiers", "result": Array<MarketTierAnswer> } | { "op": "untiered_history", "result": Array<boolean> } | { "op": "price_from_rule", "result": number | null } | { "op": "listing_price", "result": number } | { "op": "review_verdicts", "result": Array<RowVerdict> } | { "op": "review_plan", "result": ReviewPlan } | { "op": "assess_listings", "result": HealthReport } | { "op": "select_drifted", "result": Array<DriftRow> } | { "op": "interrupted_batch", "result": InterruptedBatch | null } | { "op": "compare_buyers", "result": BuyerComparison } | { "op": "calendar_events", "result": Array<DatedEvent> } | { "op": "sell_rows_put", "result": number } | { "op": "sell_rows_drop", "result": boolean } | { "op": "sell_results", "result": Array<SellResult> } | { "op": "set_advice", "result": RowAdvice | null } | { "op": "sell_tags", "result": Array<AvailableTag> } | { "op": "sell_empty_reason", "result": EmptyReason } | { "op": "tag_groups", "result": Array<TagGroup> } | { "op": "top_tags", "result": Array<string> } | { "op": "split_by_trades", "result": TradeSplit } | { "op": "select_session", "result": SessionPlan } | { "op": "refresh_candidates", "result": Array<SessionCandidate> } | { "op": "session_budget", "result": SessionBudget } | { "op": "ledger_totals", "result": LedgerTotals } | { "op": "ledger_since", "result": Array<number> } | { "op": "ledger_sets", "result": Array<LedgerSet> } | { "op": "ledger_shares", "result": Array<ItemShare> } | { "op": "ledger_lines", "result": Array<Array<LedgerLine>> } | { "op": "top_sellers", "result": TopSellers } | { "op": "median_week", "result": number | null } | { "op": "ducat_basket", "result": DucatBasket } | { "op": "baro_phase", "result": BaroPhase } | { "op": "baro_stock_rank", "result": Array<RankedStock> } | { "op": "diff_owned", "result": Array<[string, number]> } | { "op": "extract_rivens", "result": Array<OwnedRiven> } | { "op": "read_rivens", "result": Array<OwnedRiven> } | { "op": "resolve_rivens", "result": Array<number | null> } | { "op": "riven_rows", "result": Array<RivenRow> } | { "op": "riven_similarity", "result": Array<number | null> } | { "op": "spliced_traits", "result": Array<string> } | { "op": "appraise_riven", "result": Appraisal } | { "op": "describe_riven_comps", "result": CompsSampleRead } | { "op": "riven_players_sample", "result": PlayersSample };

export type WeekPlat = { plat: number,
/**
 * The current week, still running.
 */
partial: boolean, };

export type YearStats = { latest: number, latestIdx: number, baseline: number, deltaPct: number | null, high: number, low: number, tradedDays: number, };

export type YearView = { stats: YearStats | null, weekly: Array<number>, };

export type YearViewsRequest = {
/**
 * Each series' daily medians, a non-number as `null`.
 */
medians: Array<Array<number | null>>,
/**
 * Defaults to 20 traded days.
 */
min_days?: number,
/**
 * Defaults to 52.
 */
buckets?: number, };

export const MAX_PLAN_ITEMS = 50 as const;

export const MAX_PER_TRADE = 6 as const;

export const MIN_PLATINUM = 5 as const;

export const MAX_PLATINUM = 3000 as const;

export const MAX_PROTECTED = 1000000 as const;

export const MAX_LIVE_QUERIES = 100 as const;

export const HIDE_RANKED_OFF = 11 as const;

export const DEFAULT_MIN_PRICE = 5 as const;

export const MIN_PRICE_OFFSET = -50 as const;

export const MAX_PRICE_OFFSET = 50 as const;

export const MAX_HEALTH_TOLERANCE = 100 as const;

export const LIQUID_VOL = 5 as const;

export const MIN_PICK_SCORE = 20 as const;

export const MIN_PICK_VOL = 3 as const;

export const REFINE_WORTH_IT = 0.15 as const;

export const DUCAT_DEAL_PLAT_PER_100D = 20.0 as const;

export const TRADEABLE_CATEGORIES = ["MiscItems","Recipes","RawUpgrades","Suits","LongGuns","Pistols","Melee","SpaceGuns","SpaceMelee","Sentinels","SentinelWeapons"] as const;
