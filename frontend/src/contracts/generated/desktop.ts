// Derived from Rust wire contracts. Run the binding export test to update.

export type AccessStatus = { revision: number, reason: string, cooldown_until_ms: number, queue_count: number, outstanding: number, restrictions: Restrictions,
/**
 * Whether listing changes are paused: the rule [`Governor`] applies to a
 * mutation. A cooldown also stops them, but ends on the clock, so a reader
 * compares `cooldown_until_ms` itself.
 */
mutations_paused: boolean, requests: number, throttles: number, cache_hits: number, cache_misses: number, queue_rejections: number, };

export type AccountOrders = { "status": "read" } & OwnOrders | { "status": "failed", error: CmdError, };

export type Allocation = { owned: number, protected: number,
/**
 * Local protection only; never authorizes posting without current orders.
 */
estimated: number | null, listed: number | null, available: number | null, };

export type Announcement = { id: string, starts_at: string, ends_at: string, title: string, body: string, source_url: string, };

export type AnnouncementFeed = { version: number, updated_at: string, messages: Array<Announcement>,
/**
 * Optional so older desktop readers, which predate it, keep accepting the feed.
 */
events?: Array<OfficialEvent>, };

export type AnnouncementNotification = { source_url: string, ends_at: string, };

export type AppIconOutcome = {
/**
 * False on a GTK Wayland session: Wayland compositors take the window and
 * taskbar icon from the installed launcher entry, and GTK 3 has no way to
 * set one per window there. The tray still changes.
 */
windowIcon: boolean, };

export type AutoScanSettings = { enabled: boolean,
/**
 * Minutes between attempts while the game is running.
 */
cadenceMinutes: number,
/**
 * Whether a background scan that finishes while the app is open replaces
 * the inventory on screen. Off means the app offers it instead.
 */
adoptAutomatically: boolean, };

export type AutoScanStatus = { enabled: boolean, cadenceMinutes: number, adoptAutomatically: boolean,
/**
 * An interactive listing flow is open, so scanning is suspended.
 */
held: boolean, gameRunning: boolean,
/**
 * Unix seconds of the last successful automatic scan.
 */
lastScanAt: number | null,
/**
 * The last failure, redacted; cleared by a success or a settings change.
 */
lastError: string | null,
/**
 * The fixed category and HTTP status of `last_error`, when one was recorded.
 */
lastFailure: FailureDetail | null,
/**
 * Unix seconds of the next scheduled attempt, when one is scheduled.
 */
nextCheckAt: number | null,
/**
 * The next attempt waits for the game to load the inventory.
 */
awaitingLoad: boolean, };

export type BaroNotification = { location: string, activation: string, expiry: string, stock_count: number | null, value: BaroNotificationValue | null, held: Array<string>, };

export type BaroNotificationValue = { best: Array<BaroPick>, more_tradeable: number, price_at: string, prices_stale: boolean, fodder_ducats: number | null, fodder_items: number | null, cheap_fodder: number | null, };

export type BaroPick = { name: string, platPerDucat: number, };

export type CipherParams = { name: string, iv: string, };

export type CmdError = { code: string, message: string,
/**
 * Fixed diagnostic category, set where the failure is classified.
 */
category?: ErrorCategory,
/**
 * HTTP status of the refused/failed request, captured at the boundary.
 */
http_status?: number, };

export type ComponentState = { "state": "unknown" } | { "state": "working" } | { "state": "failing", area: ProblemArea, code: ProblemCode, http_status?: number | null, };

export type ComponentStates = { scan: ComponentState, definitions: ComponentState, market: ComponentState, update: ComponentState, overlay: ComponentState, trades: ComponentState, sign_in: ComponentState, presence: ComponentState, watches: ComponentState, listings: ComponentState, storage: ComponentState, };

export type DigestNotification = { opportunities: Array<DigestOpportunity>, inventory_at: string, price_at: string, };

export type DigestOpportunity = { name: string, quantity: number, price: number, };

export type EncryptedBlob = { format: string, created: string, kdf: KdfParams, cipher: CipherParams, ciphertext: string, };

export type ErrorCategory = "game_not_running" | "credentials_not_found" | "scan_busy" | "endpoint_rejected" | "permission_denied" | "numeric_out_of_range" | "not_found" | "timeout" | "signature_error" | "connection_error" | "unclassified_error";

export type Evidence = { "kind": "none", "gap": Gap } | { "kind": "unwatched" } | { "kind": "watched_old" } | { "kind": "watched" };

export type FailureDetail = { category: ErrorCategory, httpStatus?: number, };

export type FrontendFailure = "startup_failed" | "render_failed" | "unhandled_error" | "unhandled_rejection";

export type GameNotice = { id: string,
/**
 * The kind of notice, e.g. "Price watch".
 */
title: string,
/**
 * The evidence, e.g. "Ash Prime Set is listed at 110p by PlayerX".
 */
detail: string,
/**
 * What to do next, e.g. "Whisper copied - press Ctrl+V in chat".
 */
hint: string | null, };

export type Gap = "no_scan" | "not_latest" | "attempt_failed" | "other_account" | "inventory_changed";

export type HeldRow = { key: string, slug: string, subtype: string | null,
/**
 * Set on ranked copies above rank 0.
 */
rank: number | null, count: number,
/**
 * Unranked copies that carry progress and cannot be traded.
 */
leveled: number,
/**
 * Ranked copies a loadout equips, or whose use the scan could not rule out.
 */
in_use: number, };

export type Holdings = {
/**
 * Unranked copies by slug, a fish's sizes together.
 */
items: { [key in string]: Allocation },
/**
 * Ranked copies by slug and rank.
 */
ranked: { [key in string]: { [key in number]: Allocation } },
/**
 * Each row by its key.
 */
rows: { [key in string]: RowHolding },
/**
 * Slugs the Keep editor can protect: unranked market items, a fish by
 * its item rather than its sizes.
 */
protectable: Array<string>,
/**
 * Whether any allocation keeps more copies than the scan holds, or an
 * order's verdict is certain ([`OrderQuantity::certain`]).
 */
conflicts: boolean,
/**
 * Whether some order has a verdict the app cannot vouch for: one the
 * player may want to check. False whenever `conflicts` is true.
 */
may_conflict: boolean,
/**
 * Whether there are listings but no order could be measured against
 * the scan (no evidence, or a listing that cannot be placed): the Keep
 * status must not read that as "nothing wrong".
 */
listings_unchecked: boolean,
/**
 * Why `listings_unchecked`, when the scan's evidence says (the game
 * says the inventory changed since it, say); `None` for listings the
 * app could not place.
 */
unchecked_why: Gap | null,
/**
 * How many listings the scan measured, of those it could: fewer means
 * some were made or raised since it, and the Keep status must say so
 * rather than call the listings checked.
 */
listings_checked: ListingsChecked,
/**
 * The goal's recipe does not resolve whole: estimates keep the parts it
 * still names, and nothing is available.
 */
goal_unresolved: boolean, issues: Array<Issue>,
/**
 * Listable rows whose copies could not be placed.
 */
unknown: number,
/**
 * Listable rows placed without current orders.
 */
unchecked: number,
/**
 * Each own order's quantity against the scan, by order id. Empty while
 * the orders are unread, and when any listing cannot be placed (a set
 * whose recipe does not resolve): a reader shows that as unchecked, not
 * as nothing wrong.
 */
orders: { [key in string]: OrderQuantity },
/**
 * Copies on each own set order, by set slug. A scan holds a set only as
 * its parts, so no row carries them, but a send for the set replaces
 * the order and must keep them. An order that lists kept copies counts
 * only the copies that fit beside what is kept.
 */
own_sets: { [key in string]: number }, };

export type HoldingsInput = { rows: Array<HeldRow>, items: { [key in string]: ItemFacts },
/**
 * Every set the goal or an open order names.
 */
recipes: { [key in string]: Recipe }, keep: Keep,
/**
 * What the trades since the scan moved (`Db::trades_since_scan`).
 */
window: TradeWindow,
/**
 * `None` when the orders could not be read; `orders_error` says why.
 */
orders: Array<Listing> | null, orders_error: string | null, scan: Scan,
/**
 * Each order's quantity in the account's order book as last read before
 * the scan's walk began, by order id; `None` when no such read is kept.
 */
book_at_scan: { [key in string]: number } | null,
/**
 * When the scan's walk began, epoch ms: with no `book_at_scan`, an order
 * created after it may list copies the scan never saw.
 */
started_at: number | null,
/**
 * Whether the scan still says what the player owns.
 */
evidence: Evidence,
/**
 * Inventory entries the scan saw that resolve to no slug, such as a relic
 * newer than the bundled catalogue; `None` when that is unknown, as for a
 * scan restored from disk. An entry that resolves to an item off the
 * market is named and does not count. Any count leaves absent items
 * unknown, which is all a relic's absence rests on.
 */
unresolved: number | null, };

export type Identity = "listable" | "set" | "relic" | "not_in_market" | "unpriced_rank" | "unpriced_variant";

export type Issue = { "kind": "goal", message: string, } | { "kind": "orders", message: string, } | { "kind": "no_scan" } | { "kind": "over_owned", slug: string, rank: number | null, } | { "kind": "missing_protected", slug: string, count: number, } | { "kind": "not_on_market", slug: string, count: number, };

export type ItemFacts = {
/**
 * The variants priced apart (a fish's sizes).
 */
subtypes: Array<string>,
/**
 * The one rank above 0 the snapshot prices.
 */
priced_rank: number | null,
/**
 * A mod or arcane: the scan misses its rank-0 copies kept in `Upgrades`,
 * so a listing at rank 0 is never judged against it. Unlike the facts
 * below, false is the side that judges, so a producer that cannot tell
 * must also leave `scanned` false.
 */
ranked: boolean,
/**
 * The scan reads the section the game keeps it in
 * (`inventory::scan_reads`): false for Ayatan sculptures and every other
 * item its market tags place outside, whose listings are never judged.
 */
scanned: boolean,
/**
 * A DE path names it, so the scan can put a count against it: a complete
 * scan without one found none (`inventory::absent_means_none`).
 */
named: boolean, };

export type ItemText = {
/**
 * The in-game description, plain text; paragraphs are separated by a
 * blank line.
 */
description: string | null,
/**
 * The effect lines at the highest rank (a mod's or arcane's maxed stats).
 */
stats: Array<string>,
/**
 * The effect lines at every rank, rank 0 first; empty unless the item has
 * more than one rank. A rank may have no lines.
 */
ranks: Array<Array<string>>,
/**
 * Mod capacity at rank 0: the cost at rank `r` is `drain + r`. Negative
 * for auras and stances, which add capacity instead, `|drain| + r` of it.
 */
drain: number | null, };

export type KdfParams = { name: string, hash: string, iterations: number, salt: string, };

export type Keep = {
/**
 * Copies of every item kept back. Ranked copies count toward it and are
 * kept by it only with `ranked`.
 */
reserve_copies: number,
/**
 * Whether `reserve_copies` covers ranked mods and arcanes: it then counts
 * an item's copies at every rank together ([`ranked_kept`]).
 */
ranked: boolean,
/**
 * Unranked copies of a named item kept back on top of the leveled ones.
 */
reserves: { [key in string]: number },
/**
 * A set whose recipe's parts are kept back.
 */
goal: string | null, };

export type KeepSettings = { plan: ProtectionPlan | null, keep_copies: number | null,
/**
 * Whether `keep_copies` covers ranked mods and arcanes.
 */
keep_ranked: boolean | null, };

export type LedgerSummary = { all_time: LedgerTotals, last_7_days: LedgerTotals, weeks: Array<WeekTotal>,
/**
 * Unranked, as [`sold_by_item`] leaves them.
 */
sold: Array<SoldItemTotal>, };

export type LedgerTotals = { sales: number, purchases: number,
/**
 * Plat received on sales.
 */
platIn: number,
/**
 * Plat spent on purchases.
 */
platOut: number, net: number, };

export type Listing = {
/**
 * The market's order id, which [`Holdings::orders`] keys its verdicts
 * by. A listing without one (a batch's projected send) gets none.
 */
id: string, slug: string, subtype: string | null,
/**
 * Above 0 only: holdings keeps rank-0 copies with the unranked ones, as
 * the scan does.
 */
rank: number | null, quantity: number,
/**
 * When the market says the order was created, epoch ms. Never when it
 * last changed: every reprice moves that.
 */
created_at: number | null, };

export type ListingOutcomes = { enabled: boolean, window_days: number, session: OutcomeGroup, manual: OutcomeGroup, };

export type ListingsChecked = { count: number, of: number, };

export type NotificationContent = { "kind": "announcement" } & AnnouncementNotification | { "kind": "baro" } & BaroNotification | { "kind": "digest" } & DigestNotification;

export type OfficialEvent = { id: string, kind: string, title: string, starts_at: string,
/**
 * Absent for a single moment such as a stream start.
 */
ends_at?: string, source_url: string, note?: string, };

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

export type OrderVerdicts = {
/**
 * How far the app vouches for the scan the verdicts rest on.
 */
evidence: Evidence,
/**
 * By order id. Empty when nothing was judged - the orders unread, or a
 * listing that could not be placed - which a reader shows as unchecked,
 * never as nothing wrong.
 */
orders: { [key in string]: OrderQuantity },
/**
 * Listings the scan measured, of those it could: My orders and the Keep
 * status say the same "M of N".
 */
checked: ListingsChecked,
/**
 * While the scan is watched, when it grows too old for the app to vouch
 * for, epoch ms: a reader asks again then, as nothing else announces it.
 */
watched_until: number | null, };

export type OutcomeGroup = { listings: number, quantity_listed: number, quantity_sold: number, within_day: WithinDeadline, within_week: WithinDeadline,
/**
 * Over listings with a sale. Absent when none sold.
 */
median_hours_to_first_sale: number | null,
/**
 * Realised unit price over listed price, on sold copies whose trade had
 * one unit price (plat for one kind of item). Absent when none did.
 */
price_ratio: number | null, priced_quantity: number, };

export type OwnOrder = { id: string, item_id: string, slug: string | null, name: string | null, side: OrderSide, platinum: number, quantity: number, per_trade: number | null, visible: boolean | null, rank: number | null, subtype: string | null,
/**
 * When the order was created, epoch ms.
 */
created_at?: number, };

export type OwnOrders = { orders: Array<OwnOrder>, unread: Array<UnreadOrder>, };

export type PresenceChoice = "online" | "ingame" | "invisible";

export type PresenceProblem = "not_verified" | "refused" | "paused" | "unreachable";

export type PresenceSettings = {
/**
 * Online in game from login to quit.
 */
followGame: boolean,
/**
 * The status following sets when Warframe closes: Online or Invisible.
 */
whenClosed: PresenceChoice,
/**
 * How long a status picked by hand is kept, in minutes; `null` keeps it
 * while TennoWorth runs.
 */
keepForMinutes: number | null, };

export type PresenceStatus = {
/**
 * A warframe.market session is unlocked, so a status can be read and set.
 */
signedIn: boolean,
/**
 * The status channel is connected and signed in.
 */
connected: boolean,
/**
 * The status warframe.market last reported; `null` until it has.
 */
status: PresenceChoice | null,
/**
 * When a timed status ends (RFC 3339), if it has a duration.
 */
statusUntil: string | null,
/**
 * When the status was set (RFC 3339).
 */
statusSetAt: string | null,
/**
 * TennoWorth keeps this status up and renews it.
 */
managed: boolean,
/**
 * Following the game is on and not paused.
 */
following: boolean,
/**
 * Following is on but paused by a status picked by hand, here or on
 * warframe.market, until the next game session.
 */
followPaused: boolean, gameRunning: boolean, problem: PresenceProblem | null,
/**
 * The server's code behind `problem`, for troubleshooting.
 */
detail: string | null, settings: PresenceSettings, };

export type ProblemArea = "scan" | "definitions" | "market" | "update" | "overlay" | "trades" | "storage" | "wfm" | "crash" | "frontend" | "webview";

export type ProblemCode = "game_not_running" | "scan_busy" | "credentials_not_found" | "permission_denied" | "endpoint_rejected" | "unsigned" | "pattern_rejected" | "reward_marker_rejected" | "http_error" | "signature_invalid" | "body_invalid" | "cache_write_failed" | "rejected" | "invalid_manifest" | "unavailable" | "install_failed" | "capture_failed" | "ocr_failed" | "layout_not_found" | "presentation_failed" | "ledger_blocked" | "log_unreadable" | "newer_schema" | "backup_failed" | "open_failed" | "diagnostics_reset" | "auth_rejected" | "keyring_unavailable" | "presence_failed" | "stream_failed" | "listing_unknown_outcome" | "panic" | "abnormal_exit" | "startup_failed" | "render_failed" | "unhandled_error" | "unhandled_rejection" | "page_crashed" | "page_memory_limit" | "page_failed" | "renderer_exited" | "browser_exited" | "gpu_exited";

export type ProblemEntry = {
/**
 * The UTC hour it happened in, e.g. `2026-12-01T12:00:00Z`.
 */
hour: string,
/**
 * The app version that recorded it.
 */
version: string, area: ProblemArea, code: ProblemCode,
/**
 * Only for problems that come with an HTTP response.
 */
http_status?: number | null,
/**
 * Only for a panic: a line in the app's own source, or `dependency`.
 */
location?: string | null,
/**
 * How often it happened in that hour.
 */
count: number, };

export type ProblemHistory = {
/**
 * False in probes and test builds, which record nothing.
 */
available: boolean, enabled: boolean,
/**
 * False when the history cannot be saved and lasts only until the app closes.
 */
saved: boolean,
/**
 * Oldest first.
 */
entries: Array<ProblemEntry>, };

export type ProtectionPlan = { reserves: { [key in string]: number }, goal: string | null, };

export type QuantityKind = "not_owned" | "excess" | "kept" | "over_listed" | "rank_short";

export type Recipe = { parts: { [key in string]: number }, error: string | null, };

export type Restrictions = { spacing_ms: number, concurrency: number, contract_spacing_ms: number, watch_interval_ms: number, pause_all: boolean, pause_background: boolean, pause_contracts: boolean, pause_mutations: boolean, pause_websockets: boolean, };

export type RowHolding = { slug: string,
/**
 * Set on ranked copies: the allocation is that rank's.
 */
rank: number | null, identity: Identity,
/**
 * This row's share of the allocation's `estimated`, for guidance.
 */
estimated: number | null,
/**
 * This row's share of the allocation's `available`: the copies a send
 * may add to the row's own order. `None` when that is unknown.
 */
free: number | null,
/**
 * Copies on this row's own order, which a send replaces. `None` when the
 * orders are unread.
 */
own_listed: number | null, };

export type Scan = "missing" | "latest" | "unverified";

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

export type SharingLevel = "nothing" | "count" | "prices" | "diagnostics";

export type SharingStatus = {
/**
 * Null for prices without the daily count, which the separate switches
 * before the scale allowed. It stays so until the player picks a level.
 */
level: SharingLevel | null,
/**
 * False in builds and launches that never send.
 */
available: boolean, chosen: boolean, count: boolean, prices: boolean,
/**
 * Riven sales are covered. False for an install that shared prices under
 * the first terms, which left riven trades out.
 */
rivens: boolean, diagnostics: boolean,
/**
 * Sales the service accepted during the current ISO week.
 */
sent_this_week: number,
/**
 * Kinds that are on but send nothing, because a stored record cannot be
 * used. [`repair_sharing`] starts them over.
 */
blocked: Array<SharingLevel>, unsaved: Unsaved | null, };

export type SoldItemTotal = { name: string, qty: number,
/**
 * Plat attributed to this item: whole-trade plat when it was the only
 * item given, else split evenly by quantity across the given items (a
 * complete set counting as one) - an honest approximation, labelled as
 * such in the UI.
 */
plat: number, trades: number, };

export type TradeWindow = { given: { [key in string]: TradedCopies },
/**
 * Copies given in sales whose listing the next scan settles: the app
 * adjusts that listing itself, so they are not held against it.
 */
settling: { [key in string]: TradedCopies }, received: Array<string>,
/**
 * A trade brought in an item no catalogue names: it may be any item.
 */
unnamed: boolean, };

export type TradedCopies = {
/**
 * Copies the log named without a rank: any rank of an item with ranks.
 */
copies: number,
/**
 * Copies by the rank recorded with them, rank 0 included.
 */
ranks: { [key in number]: number }, };

export type UnreadOrder = { id: string | null, slug: string | null, name: string | null, };

export type Unsaved = { level: SharingLevel,
/**
 * It is kept in a file instead, so a restart stays stopped. If not, a
 * restart shares again, without anything from while it was stopped.
 */
survives_restart: boolean, };

export type WatchOffer = { watch_id: number, slug: string, name: string,
/**
 * The watch's side: 'sell' watches asks (the player buys), 'buy' watches
 * bids (the player sells).
 */
side: string, threshold: number, price: number, rank: number | null, subtype: string | null,
/**
 * The other player's in-game name.
 */
player: string, whisper: string,
/**
 * Unix seconds when the order was seen.
 */
seen_at: number,
/**
 * Unix seconds of the one recheck, once it has run.
 */
rechecked_at: number | null,
/**
 * The recheck's answer: does an order at or past the threshold remain?
 */
still_listed: boolean | null, };

export type WatchOutcome = { id: number, slug: string, name: string, side: string, threshold: number,
/**
 * The price the watch is judged against (lowest other ask for 'sell',
 * highest other bid for 'buy'); `None` when the book was empty or the
 * lookup failed.
 */
price: number | null,
/**
 * Condition met right now.
 */
satisfied: boolean,
/**
 * Condition met AND not notified within [`REARM_AFTER_SECS`] → notify.
 */
fire: boolean, };

export type WeekTotal = {
/**
 * Local midnight on the Monday that starts the week, in ms.
 */
start: number, plat: number, sales: number,
/**
 * The current week, still running: a short bar is not a drop.
 */
partial: boolean, };

export type WithinDeadline = { eligible: number, sold: number, };

export const WATCH_FIRED_EVENT = "watch-fired" as const;

export const WFM_ACCESS_EVENT = "wfm-access-changed" as const;

export const INVENTORY_SCANNED_EVENT = "inventory-scanned" as const;

export const TRADE_DETECTED_EVENT = "trade-detected" as const;

export const LEDGER_CHANGED_EVENT = "ledger-changed" as const;

export const RECORDING_CHANGED_EVENT = "recording-changed" as const;

export const INVENTORY_CHANGED_EVENT = "inventory-changed" as const;

export const ALLOWANCE_CHANGED_EVENT = "trade-allowance-changed" as const;

export const NOTIFICATIONS_EVENT = "notifications-changed" as const;

export const MARKET_REFRESHED_EVENT = "market-refreshed" as const;

export const HISTORY_REFRESHED_EVENT = "history-refreshed" as const;

export const ANNOUNCEMENTS_CHANGED_EVENT = "announcements-changed" as const;

export const LIVE_TOP_PROGRESS_EVENT = "live-top-progress" as const;

export const TRAY_HINT_EVENT = "tray-hint" as const;

export const UPDATE_AVAILABLE_EVENT = "update-available" as const;

export const UPDATE_PROGRESS_EVENT = "update-progress" as const;

export const RELIC_OVERLAY_UPDATE_EVENT = "relic-overlay:update" as const;

export const RELIC_OVERLAY_HIDE_EVENT = "relic-overlay:hide" as const;

export const WATCH_OFFER_EVENT = "watch-offer-changed" as const;

export const PRESENCE_CHANGED_EVENT = "presence-changed" as const;

export const RELIC_RECOMMENDATION_CONFIDENCE = 0.9 as const;

export const OVERLAY_CARD_SCALE_MIN = 0.75 as const;

export const OVERLAY_CARD_SCALE_MAX = 1.5 as const;

export const WATCH_OFFER_FRESH_SECS = 900 as const;

export const IN_GAME_CATEGORIES = ["watches", "trades"] as const;

export const AUTO_SCAN_CADENCE_CHOICES = [15, 30, 60] as const;

export const MAX_WATCHES = 30 as const;

export const PRESENCE_KEEP_FOR_CHOICES = [30, 60, 120, 240] as const;

export const APP_ICON_COLOURS = ["blue", "ink", "rag"] as const;
