// Shared snapshot, inventory, and desktop command data contracts. Optional
// snapshot surfaces retain their unknown/missing states at each consumer.

import type { SellBoard } from './generated/domain';

// market.json

/** Per-slug market entry baked by `tennoworth-pipeline build`. */
export interface MarketItemEntry {
  price_basis?: 'unit';
  avg: number;
  low_sell: number;
  top_buy: number;
  vol: number;
  ratio: number;
  buys: number;
  sells: number;
  // Extended fields. Older snapshots may omit them; consumers must guard.
  tags?: string[];
  ducats?: number | null;
  low5_avg?: number; // avg of the ~5 cheapest live asks (depth-aware current price); 0/absent on older snapshots
  low20_avg?: number; // avg of the ~20 cheapest live asks, clamped like low5; 0/absent on older snapshots
  vol_28d?: number; // mean daily volume of the 28 days before `vol`'s two; 0/absent when unknown
  median_now?: number; // latest daily median ("today"); falls back to median_90d on pre-split snapshots
  median_90d?: number; // median OF the 90-day daily medians (the baseline, not "today")
  /** With fewer than three traded days the medians above are 0; this is the
   *  median of those one or two days. It may cap an ask, never raise one.
   *  Absent when there is a baseline, and on older snapshots. */
  thin_median?: number;
  medians_7d?: number[];
  donch_top_90d?: number;
  donch_bot_90d?: number;
  /** The max-rank tier of a ranked mod or arcane, which trades as its own
   *  product. Every field above describes rank 0. Absent on unranked items, on
   *  a top rank that has not traded in 90 days, and on older snapshots. */
  ranked?: RankedMarketEntry;
  /** warframe.market's top rank, for an item listed by rank. Absent on
   *  unranked items and older snapshots. */
  max_rank?: number;
  /** The variants priced apart, in warframe.market's order: a fish's sizes,
   *  smallest first. An inventory scan reads a fish's size against these.
   *  Absent until a variant has figures of its own. */
  subtypes?: string[];
  /** Each of `subtypes` that traded in the last 90 days, at rank 0. When
   *  present, the fields above describe the busiest variant alone. */
  by_subtype?: Record<string, SubtypeMarketEntry>;
}

export type SubtypeMarketEntry = Omit<RankedMarketEntry, 'rank'> & { ratio: number };

export interface RankedMarketEntry {
  rank: number;
  avg: number;
  low_sell: number;
  low5_avg: number;
  low20_avg: number;
  top_buy: number;
  vol: number;
  buys: number;
  sells: number;
  median_now: number;
  median_90d: number;
  thin_median?: number;
}

/** `market-public.json`: the fields the site's prerendered pages read, listed
 *  in tests/fixtures/public-market/fields.json and written beside market.json. */
export interface PublicMarket {
  updated_at: string;
  platform: string;
  catalog?: Record<string, string> | null;
  set_to_parts?: Record<string, SetEntry> | null;
  items: Record<string, Pick<MarketItemEntry, 'price_basis' | 'median_now' | 'median_90d' | 'medians_7d' | 'vol' | 'ducats' | 'tags' | 'subtypes'>>;
}

/** Component path → display info, baked from warframestat parent walk. */
interface PathInfo {
  name: string;
  slug: string;
  category: string;
}

/** Set slug → constituent parts, baked from warframestat parent walk. */
interface SetEntry {
  name: string;
  parts: Array<{ slug: string; component_name: string; quantity?: number }>;
}

/** Single drop entry on a relic, from DE's `ExportRelicArcane`. */
interface RelicReward {
  reward_slug: string;
  reward_name: string;
  rarity: string;
  /** Intact drop chance, kept as a bare number so consumers written against
   *  the older single-tier surface keep working. Prefer `chances`. */
  chance: number;
  /** Drop chance at each refinement. Derived, not published: DE ships four
   *  uniqueName variants per relic whose reward lists are identical, so
   *  refinement changes the odds and not the contents, and the odds come from
   *  the pipeline's rarity table. Absent on snapshots built before 2026-08. */
  chances?: Record<'intact' | 'exceptional' | 'flawless' | 'radiant', number>;
  /** How many copies drop. Effectively always 1 for prime parts. */
  item_count?: number;
}

/** Prime-part vault state. `vaulting-soon` is an estimated vault within 60 days
 *  (tests/fixtures/vault-soon.json) - the window the advisor says to hold in. */
export type VaultStatus = 'vaulted' | 'vaulting-soon' | 'available';

/** Baro Ki'Teer schedule, baked from warframestat at build time so the
 *  Baro view needs no runtime warframestat fetch. */
/** One line of Baro's stock. `item` is the display name - resolve it through
 *  `market.catalog` (display_name_lower → slug) to join it to prices. */
export interface BaroStock {
  item: string;
  ducats?: number;
  credits?: number;
  /** WFM slug, when the line is a tradeable item. **Absent means unpriceable**
   *  - cosmetics and bundles have no market listing, and a consumer must show
   *  them without a price rather than treating a missing price as zero. */
  slug?: string;
  /** DE's `/Lotus/...` path for the line, so a consumer can join without a
   *  display-name match. */
  unique?: string;
}

interface Baro {
  activation: string;
  expiry: string;
  location: string;
  /** "Baro'Ki Teel". Present only on worldState-sourced snapshots. */
  character?: string;
  /** What he is selling. Only obtainable during his ~48h visit - the upstream
   *  endpoint returns an empty list between visits and publishes no schedule or
   *  history - so the scraper carries the last captured list forward. That
   *  means this can describe a PAST visit: compare `inventory_for` against
   *  `activation` before calling it current. Absent until his first visit
   *  after 2026-08-10, when the capture shipped. */
  inventory?: BaroStock[];
  /** The `activation` this stock was captured during. */
  inventory_for?: string;
}

/** Full market.json shape. Optional fields cover older snapshots that
 *  pre-date a feature (vault status, relic rewards, etc.). */
export interface RivenWeapon {
  name: string;
  disposition: number;
  group?: string;
  riven_type?: string;
  req_mr?: number;
  /** The weapon's in-game `/Lotus/...` path - how a scanned riven's `compat`
   *  fingerprint field resolves to this slug. */
  game_ref?: string;
}

export interface RivenDispoChange {
  slug: string;
  name: string;
  from: number;
  to: number;
  /** When the pipeline first saw the new value (ISO) - not DE's patch time. */
  seen_at: string;
}

/** One stat of WFM's `/riven/attributes` manifest, keyed by the fingerprint's
 *  DE tag (`game_ref`). `unit === 'percent'` stats display ×100. */
export interface RivenAttribute {
  game_ref: string;
  slug: string;
  name: string;
  unit?: string;
}

export interface RivenSurface {
  weapons?: Record<string, RivenWeapon>;
  changes?: RivenDispoChange[];
  attributes?: RivenAttribute[];
}

/** One price band from DE's weekly riven stats file, per weapon × reroll-state. */
export interface RivenStatTier {
  avg: number;
  median: number;
  min: number;
  max: number;
  stddev: number;
  pop: number;
}

/** DE weekly riven prices (`market.riven_stats`), keyed by WFM slug. Only the
 *  reroll-states DE actually observed appear. */
export interface RivenStatsSurface {
  [slug: string]: {
    name: string;
    unrolled?: RivenStatTier;
    rolled?: RivenStatTier;
    /** The same bands on PS4 / Xbox / Switch, where DE published them
     *  alongside a weapon PC also saw. Console riven markets diverge sharply
     *  from PC's and their samples are far smaller - read the `pop` before
     *  reading the median. Absent on older snapshots. */
    platforms?: Partial<
      Record<'ps4' | 'xb1' | 'swi', { unrolled?: RivenStatTier; rolled?: RivenStatTier }>
    >;
  };
}

/** One dated prime from the calendar surface, keyed by its WFM set slug.
 *  Dates are ISO days; `est_vault_date` is the cadence estimate when DE
 *  hasn't vaulted it yet (and equals `vault_date` once it has). */
export interface CalendarPrime {
  name: string;
  released?: string;
  vaulted: boolean;
  vault_date?: string;
  est_vault_date?: string;
  /** The day DE returned it to the drop tables for good (Prime Legends);
   *  `vaulted` is then false. The native advisor reads it. */
  unvaulted?: string;
}

/** One 28-day Prime Resurgence rotation (Varzia reprinting those primes'
 *  relics). `frames` are WFM set slugs. */
export interface ResurgenceRotation {
  from: string;
  to: string;
  frames: string[];
  pack?: string;
}

export interface CalendarSurface {
  primes?: Record<string, CalendarPrime>;
  /** Also names what Varzia sells: `sets` and `relics` by slug, and the DE
   *  paths of the rest in `unmatched`, absent on older snapshots. */
  resurgence_current?: (ResurgenceRotation & { sets?: string[]; relics?: string[]; unmatched?: string[] }) | null;
  resurgence?: ResurgenceRotation[];
}

/** One row of the homepage's hand-off strip, picked and scored by the
 *  pipeline with the desktop's sell priority (`pipeline::handoff`). `owned`
 *  is a sample count. */
export interface HandoffPick {
  slug: string;
  owned: number;
  score: number;
}

export interface Market {
  updated_at: string;
  platform: string;
  item_count: number;
  catalog_count: number;
  catalog: Record<string, string>;
  items: Record<string, MarketItemEntry>;
  partial?: boolean;
  path_to_info?: Record<string, PathInfo>;
  set_to_parts?: Record<string, SetEntry>;
  relic_rewards?: Record<string, RelicReward[]>;
  vault_status?: Record<string, VaultStatus>;
  baro?: Baro | null;
  /** Riven weapon dispositions from WFM's manifest + a rolling 90-day change
   *  log the pipeline diffs on every run. A change, either way, moves the
   *  prices of that weapon's rivens. */
  rivens?: RivenSurface | null;
  /** DE's weekly riven price bands per weapon × reroll-state (see
   *  `fetch_riven_stats` in wfm-scrape). Absent on older snapshots. */
  riven_stats?: RivenStatsSurface | null;
  /** Prime release/vault dates + Resurgence rotations (see `fetch_calendar`
   *  in wfm-scrape). A new prime set warframestat does not date yet is dated
   *  by its warframe.market listing day (`date_unlisted_primes`). Absent on
   *  older snapshots. */
  calendar?: CalendarSurface | null;
  source?: string;
  // Per-surface fetch timestamps (ISO). On a CSV-only rebuild these can lag
  // `updated_at` - prices refreshed but the vendor surfaces (baro/relics/
  // vault/sets) did not. Lets the UI flag a stale schedule/vault surface.
  surface_fetched_at?: Record<string, string>;
  /** Digital Extremes provenance + the surfaces only worldState provides.
   *  Absent on snapshots built before the DE ingest landed (2026-08). */
  de?: DeSurface | null;
  /** Build costs from DE's recipe tree, keyed by the slug of the item the
   *  recipe PRODUCES. Absent on older snapshots. */
  recipes?: Record<string, RecipeEntry> | null;
  /** DE's annual usage telemetry, keyed by the PARENT's slug (a part inherits
   *  its set's figure - see `market_domain::scoring::UsageIndex`). Absent on older snapshots. */
  usage?: Record<string, UsageRecord> | null;
  /** Compact immutable annual history for same-category percentage-point
   *  comparisons. Historical rows intentionally omit Mastery-Rank curves. */
  usage_history?: UsageHistorySurface | null;
  event_rewards?: EventRewardsSurface | null;
  surface_provenance?: Record<string, {
    disposition: 'published_fresh' | 'merged_partial' | 'cleared_authoritative_empty'
      | 'preserved_unavailable' | 'preserved_unchanged' | 'preserved_invalid'
      | 'empty_unavailable' | 'empty_unchanged' | 'empty_invalid';
    attempted_at: string;
    data_fetched_at: string;
    source?: string;
  }>;
  /** Absent on snapshots built before the pipeline published it. */
  handoff_sample?: HandoffPick[] | null;
  /** The desktop's advice for every item, worked out by the pipeline because it
   *  needs the year of history. Absent on snapshots built before it did. */
  sell_board?: SellBoard | null;
}

export interface EventRewardItem {
  unique: string;
  name: string;
  slug?: string;
  quantity: number;
}

export interface EventRewardGroup {
  kind: 'milestone' | 'final' | 'bonus';
  threshold?: number;
  credits?: number;
  rewards: EventRewardItem[];
}

export interface EventRewardEntry {
  id: string;
  source: 'goal' | 'event';
  title: string;
  starts_at: string;
  ends_at: string;
  completeness: 'complete' | 'partial' | 'unknown';
  groups: EventRewardGroup[];
}

export interface EventRewardsSurface {
  goals?: Record<string, EventRewardEntry>;
  events?: Record<string, EventRewardEntry>;
}

/** One item's share of its category's usage, with its Mastery-Rank curve.
 *  Percentages, and `year` says how fresh: DE publishes annually, in arrears. */
export interface UsageRecord {
  name: string;
  category: string;
  year: number;
  share: number;
  peak_mr: number;
  by_mr: number[];
}

export interface UsageHistoryRecord {
  name: string;
  category: string;
  share: number;
}

export interface UsageHistorySurface {
  years: number[];
  by_year: Record<string | number, Record<string, UsageHistoryRecord>>;
}

/** One ingredient line. **No `slug` means it cannot be bought** - resources
 *  like Orokin Cells, which a build plan must list as an unchecked
 *  requirement rather than cost. */
export interface RecipeIngredientEntry {
  name: string;
  count: number;
  slug?: string;
}

export interface RecipeEntry {
  /** Credits the foundry charges. */
  build_price?: number;
  /** Foundry time in seconds. */
  build_time?: number;
  /** Plat to skip the wait. */
  rush_price?: number;
  ingredients?: RecipeIngredientEntry[];
}

/** One announced Prime Vault rotation. `items` are DE `/Lotus/...` paths -
 *  bundle SKUs, so most have no WFM slug; the value is the *dates*. */
export interface VaultRotation {
  activation: string;
  expiry?: string;
  items: string[];
}

/** Darvo's daily deal. */
export interface DailyDeal {
  item: string;
  expiry: string;
  discount?: number;
  original_price?: number;
  sale_price?: number;
  stock?: number;
  sold?: number;
}

/** An alert reward. `slug` is present only when the market catalogue knows it. */
export interface WorldAlertReward {
  item: string;
  count: number;
  slug?: string;
}

/** A worldState alert: a mission open for a few days with a fixed reward. */
export interface WorldAlert {
  id: string;
  activation: string;
  expiry: string;
  rewards: WorldAlertReward[];
  credits?: number;
}

/** A game-wide booster. `upgrade` is DE's code, e.g. GAMEPLAY_PICKUP_AMOUNT. */
export interface WorldBooster {
  activation: string;
  expiry: string;
  upgrade: string;
  operation?: string;
  value: number;
}

/** The running Nightwave season. */
export interface NightwaveSeason {
  activation: string;
  expiry: string;
  intermission: boolean;
}

export interface DeSurface {
  /** Export manifest basename → content hash. Provenance: it says exactly
   *  which build of DE's data every derived surface came from. */
  hashes?: Record<string, string>;
  /** Manifests whose hash moved on the last cycle - a patch-day signal. */
  changed?: string[];
  /** Whether worldState answered. `false` means baro / vault_rotation / deals
   *  are carried over and should be labelled stale. */
  world_ok?: boolean;
  vault_rotation?: VaultRotation[];
  deals?: DailyDeal[];
  alerts?: WorldAlert[];
  boosters?: WorldBooster[];
  /** None or one season. */
  nightwave?: NightwaveSeason[];
  /** `{slug: ducats}` for exactly the slugs DE's recipe tree set - provenance,
   *  so a later pipeline run can tell its own overrides from warframe.market's
   *  values. Consumers read `items[slug].ducats`, not this. */
  ducats?: Record<string, number>;
}

// inventory.json

/** A leveled mod instance from `Upgrades[]`. UpgradeFingerprint is a
 *  JSON STRING (not an object) - we parse `lvl` defensively. */
export interface InventoryUpgrade {
  ItemType: string;
  UpgradeFingerprint?: string;
  ItemId?: { $oid: string };
}

/** A stack entry from RawUpgrades / MiscItems / Suits / etc. Instance
 *  categories (Suits, LongGuns, Pistols, Melee, SpaceGuns, SpaceMelee,
 *  Sentinels, SentinelWeapons) carry `XP` per array element (one owned
 *  copy) instead of `ItemCount`; any XP > 0 makes that copy untradeable
 *  in-game. Stack categories have `ItemCount` and no `XP`. */
export interface InventoryStackEntry {
  ItemType?: string;
  Type?: string;
  ItemCount?: number;
  XP?: number;
}

/** Top-level inventory shape. DE's inventory emits ~200 keys;
 *  we only assert on the ones we read. */
export interface Inventory {
  Upgrades?: InventoryUpgrade[];
  RawUpgrades?: InventoryStackEntry[];
  MiscItems?: InventoryStackEntry[];
  Recipes?: InventoryStackEntry[];
  Suits?: InventoryStackEntry[];
  LongGuns?: InventoryStackEntry[];
  Pistols?: InventoryStackEntry[];
  Melee?: InventoryStackEntry[];
  SpaceGuns?: InventoryStackEntry[];
  SpaceMelee?: InventoryStackEntry[];
  Sentinels?: InventoryStackEntry[];
  SentinelWeapons?: InventoryStackEntry[];
  // Open shape - many other keys exist but we don't read them.
  [k: string]: unknown;
}

// wfstat-catalog.json (baked from warframestat.us at build time)

/** Slim per-item info we cache in IndexedDB (key `wfstat-items-v3`). */
export interface SlimItemInfo {
  name: string;
  category: string | null;
}

// App-internal

/** A resolved owned record. Keyed by composite `${slug}|${subtype ?? ''}`
 *  in the owned Map so each relic refinement is its own row, and ranked
 *  copies by `${slug}||${rank}` (see `market_domain::inventory::owned_key`). */
export interface OwnedRecord {
  count: number;
  name: string;
  type: string;
  slug: string;
  subtype: string | null;
  /** Highest `lvl` seen across instances of this item in `Upgrades`.
   *  `null` = no individualised instance at all (always show). */
  kept_lvl: number | null;
  /** Count of owned instances with XP > 0 - copies Warframe has flagged
   *  untradeable because they've been leveled. 0 for stack categories
   *  (MiscItems, Recipes, RawUpgrades), which have no per-instance XP. */
  leveled: number;
  /** Set on a row of ranked copies of a mod or arcane: their rank. The
   *  unranked row has none. Only Sell and its listing checks read these
   *  rows; everything else counts unranked copies (see `unrankedOwned`). */
  rank?: number;
  /** Of a ranked row's copies, those a loadout equips or whose use the scan
   *  could not rule out. Never offered for sale. */
  in_use?: number;
  /** Where the copies in use are equipped. Absent when none are, and on a
   *  scan saved before loadouts were recorded. */
  used_by?: import('./generated/domain').UsedBy;
}

// Desktop transport (Tauri IPC)

export interface PingResponse {
  ok: boolean;
  platform?: string;
  app_version?: string;
  /** Running under gamescope (Steam Gaming Mode). */
  gaming_mode?: boolean;
}

export interface OverlaySettings {
  enabled: boolean;
  autoDetect: boolean;
  shortcut: string;
  scale: number;
  livePrices: boolean;
  showOwned: boolean;
  diagnostics: boolean;
  /** `auto` follows the game's EE.log; otherwise a warframe.market language code. */
  ocrLanguage: OverlayLanguage;
}

/** The reward-name languages the native overlay can read (`overlay/language.rs`). */
export const OVERLAY_LANGUAGES = ['en', 'de', 'es', 'fr', 'it', 'ja', 'ko', 'pl', 'pt', 'ru', 'tr', 'uk', 'zh-hans', 'zh-hant'] as const;
export type OverlayLanguage = 'auto' | (typeof OVERLAY_LANGUAGES)[number];

export interface OverlayStageTimings {
  captureMs: number;
  sparseOcrMs: number;
  slotOcrMs: number;
  matchingMs: number;
  cachedDisplayMs: number;
  livePriceRefreshMs: number;
  totalMs: number;
}

export interface OverlayLastRun {
  outcome: string;
  triggerSource: string;
  expectedSlots: number;
  recognizedSlots: number;
  timings: OverlayStageTimings;
  diagnosticsDirectory?: string;
}

export interface OverlayStatus {
  state: 'disabled' | 'waiting-for-game' | 'needs-permission' | 'watching' | 'recognizing' | 'showing' | 'error';
  backend: 'windows-window' | 'x11-window' | 'wayland-xwayland' | 'gamescope-screenshot' | 'unsupported';
  presentationBackend: 'wayland-layer-shell' | 'tauri-window';
  placement: 'anchored' | 'side-panel';
  ocrReady: boolean;
  /** The language reward names are being read in. */
  ocrLanguage: string;
  /** Why that is not the chosen language yet (model preparing, unsupported, failed). */
  ocrLanguageNote?: string;
  lastRun?: OverlayLastRun;
  message?: string;
}

export interface RelicOverlayResult {
  captureId: string;
  capturedAt: string;
  scale: number;
  slots: Array<{
    index: number;
    box: { x: number; y: number; width: number; height: number };
    rawText: string;
    name?: string;
    slug?: string;
    confidence: number;
    cachedPlatinum?: number;
    livePlatinum?: number;
    ducats?: number;
    owned?: number;
    bestPlatinum: boolean;
    bestDucats: boolean;
  }>;
}

declare global {
  interface Window {
    __TENNOWORTH_RELIC_OVERLAY_UPDATE__?: (result: RelicOverlayResult) => void;
    __TENNOWORTH_RELIC_OVERLAY_HIDE__?: () => void;
    /** Rust pushes the in-game notice here; `null` hides it. */
    __TENNOWORTH_GAME_NOTICE__?: (notice: import('./desktop').GameNotice | null) => void;
  }
}

/** Plan items submitted to wfm-trading via `submit_plan`. */
export interface TradeAllowance {
  remaining: number | null;
  mastery_rank: number | null;
  observed_at: number | null;
  utc_day: number;
  snapshot_id: number | null;
  confidence: 'scanned' | 'tracked' | 'estimated' | 'unknown';
  reason: string | null;
  monitoring: boolean;
}

export interface TradeSessionState {
  set_recipes: Record<string, Record<string, number>>;
  allowance: TradeAllowance;
  /** Each item's and set's copies, counted natively from holdings. */
  copies: Record<string, import('./generated/desktop').SessionCopies>;
  /** Whether the account's orders were read whole; without them a plan goes on the estimates. */
  orders_read: boolean;
  /** The account's live sell orders; null when unread. */
  listings: number | null;
  bulk_slugs: string[];
  supported_slugs?: string[] | null;
  /** What an estimated batch may hold while the account is closed and `supported_slugs` is unknown. */
  snapshot_slugs?: string[] | null;
}

export interface SessionConstraint { snapshot_id: number; utc_day: number; budget: number }
export type ReviewedOrder = { state: 'new' } | {
  state: 'existing'; id: string; platinum: number; quantity: number; per_trade: number | null; visible: boolean;
};

export interface PlanItemInput {
  inventory_snapshot_id?: number;
  slug: string;
  platinum: number;
  quantity: number;
  /** Reviewed units per transaction; omitted callers retain the bulk default. */
  per_trade?: number;
  session?: SessionConstraint;
  reviewed_order?: ReviewedOrder;
  order_type: 'sell' | 'buy';
  visible: boolean;
  rank?: number;
  subtype?: string;
  reference_low_sell?: number;
}

/** PATCH fields for a single order (price / quantity / visible / rank). */
export interface OrderPatch {
  platinum?: number;
  quantity?: number;
  visible?: boolean;
  rank?: number;
}

/** Single per-item result of a listing plan or order edit. */
export interface ItemResult {
  slug: string;
  status: 'ok' | 'skipped' | 'error' | 'pending' | 'uncertain_mutation';
  message?: string | null;
  order_id?: string | null;
  /** 'created' | 'updated' - how an ok row landed on WFM (absent on errors
   *  and on results recorded before reconciliation). */
  action?: 'created' | 'updated' | null;
}

export interface PlanResponse {
  plan_id: string;
  results: ItemResult[];
  /** Local journal recording failed after an outcome was observed. */
  durability_error?: string | null;
}

/** Pending-plan persistence shape - kept on disk in `pending_plan.json`. */
interface PendingPlanItem {
  slug: string;
  platinum: number;
  quantity: number;
  per_trade?: number | null;
  session?: SessionConstraint | null;
  reviewed_order?: ReviewedOrder | null;
  /** The account's order as read just before an unconfirmed send. */
  sent_against?: ReviewedOrder | null;
  order_type: 'sell' | 'buy';
  visible: boolean;
  rank?: number | null;
  subtype?: string | null;
  reference_low_sell?: number | null;
  /** Mirrors the journal's vocabulary, including an outcome the market never
   *  confirmed - see `PendingItem`'s status constants in `wfm-trading`. */
  status: 'pending' | 'uncertain_mutation' | 'ok' | 'error';
  message?: string | null;
  order_id?: string | null;
}

export interface PendingPlan {
  plan_id: string;
  started_at: string;
  items: PendingPlanItem[];
}
