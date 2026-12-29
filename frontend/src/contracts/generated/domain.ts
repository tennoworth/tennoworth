// Derived from Rust wire contracts. Run the binding export test to update.

export type Act = "sell_now" | "wait";

export type Advice = "sell_now" | "hold" | "neutral";

export type AdviceAnswer = { verdicts: { [key in string]: Verdict }, history: HistoryState, };

export type AdvisorRequest = { slugs: Array<string>, market: unknown, history: unknown, now_ms: number, };

export type BaroPick = { name: string, platPerDucat: number, };

export type BaroRequest = { stock: Array<BaroStock>, market: unknown,
/**
 * None means inventory evidence is unavailable, rather than an empty scan.
 */
owned: Array<PlannerOwned> | null, };

export type BaroRow = { price: number | null, baseline: number | null, vol: number | null, platPerDucat: number | null, verdict: BaroVerdict, item: string, slug?: string, unique?: string, ducats?: number, credits?: number, };

export type BaroStock = { item: string, slug?: string, unique?: string, ducats?: number, credits?: number, };

export type BaroValue = { rows: Array<BaroRow>, best: Array<BaroPick>, moreTradeable: number, fodderDucats: number | null, fodderItems: number | null, cheapFodder: number | null, };

export type BaroVerdict = "flip" | "hold" | "thin" | "skip" | "unpriced";

export type Basis = "calendar" | "price";

export type BoardAnswer = {
/**
 * Null when the row says why it gives no order: a reprint whose price is
 * holding, or a price falling on heavy selling.
 */
act: Act | null, basis: Basis,
/**
 * The calendar's reason; absent when the price position decided.
 */
cause?: Cause, };

export type BuildPath = { kind: BuildPathKind, plat: number, credits: number, seconds: number, unverified: Array<RecipeIngredient>, savingVsSet: number, platKnown: boolean, recipesKnown: boolean, };

export type BuildPathKind = "buy-set" | "buy-parts-build" | "buy-parts-rush" | "sell-spares";

export type BuildPlan = { setSlug: string, setName: string, have: Array<HavePart>, missing: Array<MissingPart>, setPrice: number | null, paths: Array<BuildPath>, incomplete: boolean, };

export type BuildRequest = { setSlug: string, setName: string, parts: Array<SetPart>, market: unknown, owned: Array<PlannerOwned>, recipes: { [key in string]: RecipeEntry } | null, };

export type BuildResult = { plan: BuildPlan, cheapest: BuildPath | null, };

export type CatalogItem = { name: string, category: string | null, };

export type Cause = { "kind": "released", days: number, } | { "kind": "unvaulted", date: string, days: number, } | { "kind": "reprint", until: string, } | { "kind": "relic_reprint", until: string, } | { "kind": "post_vault", days: number, } | { "kind": "year_high", pct: number, high: number, } | { "kind": "vault_soon", date: string, days: number, } | { "kind": "settled" };

export type CompleteSet = { set_slug: string, set_name: string,
/**
 * Whole sets the owned parts make.
 */
copies: number, parts: Array<SetRecoPart>,
/**
 * What the set would sell for: its clearing price.
 */
set_price: number, set_vol: number,
/**
 * What one set's worth of the parts would sell for together.
 */
parts_price: number, set_wins: boolean, };

export type DemandRead = { usage: UsageEntry | null, inherited: boolean, liquidity: Liquidity, band: MasteryBand | null, };

export type DomainRequest = { "operation": "normalize_inventory", "input": InventoryRequest } | { "operation": "score_inventory", "input": ScoreInventoryRequest } | { "operation": "trade_session", "input": SessionRequest } | { "operation": "advisor", "input": AdvisorRequest } | { "operation": "history", "input": HistoryRequest } | { "operation": "relic_plan", "input": PlannerRequest } | { "operation": "set_recos", "input": PlannerRequest } | { "operation": "complete_sets", "input": PlannerRequest } | { "operation": "ducat_plan", "input": DucatRequest } | { "operation": "baro_value", "input": BaroRequest } | { "operation": "build_plan", "input": BuildRequest };

export type DomainResponse = { "operation": "normalize_inventory", "result": NormalizedInventory } | { "operation": "score_inventory", "result": Array<ScoredInventoryFact> } | { "operation": "trade_session", "result": SessionPlan } | { "operation": "advisor", "result": AdviceAnswer } | { "operation": "history", "result": HistoryAnalysis } | { "operation": "relic_plan", "result": Array<RelicPlanEntry> } | { "operation": "set_recos", "result": Array<SetReco> } | { "operation": "complete_sets", "result": Array<CompleteSet> } | { "operation": "ducat_plan", "result": DucatResult } | { "operation": "baro_value", "result": BaroValue } | { "operation": "build_plan", "result": BuildResult };

export type DucatPlan = { picks: Array<ScrapCandidate>, ducats: number, platGivenUp: number, short: number, heldBack: Array<ScrapCandidate>, };

export type DucatRequest = { owned: Array<PlannerOwned>, market: unknown, target: number,
/**
 * Defaults to `planners::ducat::KEEP_ABOVE_PLAT` in market-domain.
 */
keepAbove: number | null, quantitiesAreAvailable?: boolean, };

export type DucatResult = { candidates: Array<ScrapCandidate>, plan: DucatPlan, };

export type HavePart = { slug: string, name: string, count: number, };

export type HistoryAnalysis = { points: Array<[number, number]>, stats: YearStats | null, weekly: Array<number>, slope30: number | null, };

export type HistoryRequest = { series: HistorySeries, min_days: number | null, buckets: number | null, };

export type HistorySeries = { median: Array<number | null>, volume: Array<number>, subtype: string | null, };

export type HistoryState = "current" | "loading" | "missing";

export type InventoryMarket = { catalog: { [key in string]: string }, path_to_info: { [key in string]: InventoryPathInfo },
/**
 * Slug → the variants the snapshot prices apart (`subtypes` of its
 * item entry). A fish's size is read against these; without them a
 * scan counts every size as one item.
 */
subtypes: { [key in string]: Array<string> }, };

export type InventoryPathInfo = { name: string, slug: string, category: string | null, };

export type InventoryRequest = { inventory: unknown, catalog: Array<[string, CatalogItem]>, market: InventoryMarket, };

export type Liquidity = "sells-today" | "underpriced" | "few-players" | "part-year" | "slow-to-sell" | "unknown";

export type LoadoutName = {
/**
 * The inventory list the loadout belongs to (`Suits`, `LongGuns`,
 * `OperatorLoadOuts`, …), for a view to word a loadout with no item.
 */
list: string,
/**
 * The game's name for the frame, weapon or companion that carries the
 * loadout. Absent for a loadout no item carries, such as the operator's.
 */
name: string | null, };

export type MasteryBand = { from: number, to: number, };

export type MissingPart = { slug: string, name: string, price: number | null, };

export type MissingSetPart = { slug: string, name: string, quantity: number, low_sell: number, };

export type NormalizedInventory = { owned: Array<[string, OwnedItem]>, unresolved: Record<string, number>, flat_count: number, };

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

export type OwnedItem = { count: number, name: string, type: string, slug: string, subtype: string | null, kept_lvl: number | null, leveled: number,
/**
 * The rank of a row of ranked copies (a mod or arcane above rank 0).
 * Absent on the unranked row, which counts the copies the game stacks.
 */
rank?: number,
/**
 * Of a ranked row's copies, those equipped in a loadout, or whose use
 * the scan could not rule out. They are never offered for sale.
 */
in_use?: number,
/**
 * Where a ranked row's copies in use are equipped, so a player can see
 * why a copy is held back without searching the arsenal.
 */
used_by?: UsedBy, };

export type PlannerOwned = { slug: string, name: string, count: number, subtype: string | null, };

export type PlannerRequest = { owned: Array<PlannerOwned>, market: unknown, limit: number | null, };

export type PriceAnchor = "suggested" | "average" | "median-90d";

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

export type QuantityKind = "not_owned" | "excess" | "kept" | "over_listed" | "rank_short";

export type RecipeEntry = { build_price?: number, build_time?: number, rush_price?: number, ingredients?: Array<RecipeIngredient>, };

export type RecipeIngredient = { name: string, count: number, slug?: string, };

export type Refinement = "intact" | "exceptional" | "flawless" | "radiant";

export type RelicDecision = { ladder: Array<RelicEv>, best: RelicEv | null, sellNow: number, movingCount: number, totalRewards: number, verdict: RelicVerdict, };

export type RelicEv = { refinement: Refinement, ev: number, traces: number, gainOverIntact: number, platPerTrace: number | null, };

export type RelicPlanEntry = { relic_slug: string, relic_name: string, owned: number, epp: number, epp_owned: number,
/**
 * What following the decision brings for every owned copy: the sale where
 * it says to sell, the refined crack less its traces where it says to
 * refine, otherwise the plain crack.
 */
stack_value: number, sell_now: number,
/**
 * The relic's own sales in 48 hours, for the slow to sell label; absent
 * when the snapshot does not say.
 */
sell_vol?: number, moving_count: number, total_rewards: number, rewards: Array<RelicPlanReward>, decision?: RelicDecision, };

export type RelicPlanReward = { slug: string, name: string, rarity: string, chance: number, low_sell: number, vol_48h: number, };

export type RelicVerdict = "crack" | "refine" | "sell-intact" | "thin" | "unknown";

export type ScoreInventoryRequest = { owned: Array<[string, OwnedItem]>, market: ScoringMarket, reserve_copies: number, spares_only: boolean,
/**
 * Each row's share of the copies native holdings leave free, by key. The
 * keep reserve is already in it, applied once per item, so a row given
 * one is not held back by `reserve_copies` again.
 */
availability?: { [key in string]: number }, };

export type ScoredInventoryFact = { key: string, sellable: number, clearing_price: number, sell_score: number, patience: boolean, ducats: number | null, plat_per_100d: number | null, potential_plat: number, raw_value: number, medians_7d: Array<number>, median_90d: number | null, delta_90d_pct: number | null, timing: Timing, demand: DemandRead, };

export type ScoringMarket = { items: { [key in string]: ScoringMarketEntry }, usage: Record<string, unknown>, set_to_parts: { [key in string]: UsageSet },
/**
 * The day each prime came out, by set (the calendar's `released`).
 */
released: { [key in string]: string }, };

export type ScoringMarketEntry = { vol: number | null, low_sell: number | null, avg: number | null, median_now: number | null, median_90d: number | null, thin_median: number | null, low5_avg: number | null, ducats: number | null, donch_top_90d: number | null, donch_bot_90d: number | null, top_buy: number | null, medians_7d: Array<number>, vol_28d: number | null, };

export type ScrapCandidate = { slug: string, name: string, spare: number, ducats: number, plat: number,
/**
 * Null is an unpriced part: it sorts before finite ratios and crosses JSON without infinity.
 */
ducatsPerPlat: number | null, totalDucats: number, totalPlat: number, };

export type SellBoard = {
/**
 * Every item the Sell table would say something about.
 */
answers: { [key in string]: BoardAnswer },
/**
 * Slugs, the most platinum changing hands first.
 */
sell_now: Array<string>, wait: Array<string>, };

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

export type SessionExclusion = { name: string, reason: string, };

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

export type SetPart = { slug: string, component_name: string, };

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

export type SpareCopies = { slug: string, name: string, count: number,
/**
 * What one copy would sell for: its clearing price.
 */
price: number,
/**
 * Its sales in 48h.
 */
vol: number, };

export type Timing = "hold" | "drop" | "peak" | "neutral";

export type UsageEntry = { name: string, category: string, year: number, share: number, peak_mr: number, by_mr: Array<number>, };

export type UsageSet = { parts: Array<UsageSetPart>, };

export type UsageSetPart = { slug: string, };

export type UsedBy = {
/**
 * Every loadout that equips one of the row's copies, by name.
 */
loadouts: Array<LoadoutName>,
/**
 * Copies held back because the scan could not tell where, or whether,
 * they are equipped.
 */
unplaced: number, };

export type Verdict = { advice: Advice, cause: Cause, reasons: Array<string>, };

export type YearStats = { latest: number, latestIdx: number, baseline: number, deltaPct: number | null, high: number, low: number, tradedDays: number, };
