import type { PingResponse, PlanItemInput, OrderPatch, PendingPlan, PlanResponse, ItemResult, Market, OverlaySettings, OverlayStatus } from './data';
import type { History } from '../domain/history';
import type { TradeReading } from './generated/web';

/**
 * Result of a desktop market refresh. `updated` is true only when a validated
 * 200 delivered a strictly-considerable snapshot in `market` (the caller decides
 * whether to swap, guarding a server rollback by comparing `updated_at`). On 304
 * / offline / error it is false with no `market` - the caller keeps what it has.
 * `updatedAt` reports the freshest snapshot the desktop now holds (fetched or
 * cached) so the staleness indicator stays correct even when nothing changed.
 */
export interface MarketRefreshResult {
  updated: boolean;
  updatedAt: string | null;
  etag: string | null;
  market?: Market;
}

/**
 * The operations the app performs natively. The desktop shell provides these capabilities through Tauri IPC.
 */
/**
 * Automatic-scan preferences and loop status. Generated from the Rust wire
 * contract, so the cadence list and the field names cannot drift from what the
 * desktop loop stores and reports.
 */
export type { AutoScanSettings, AutoScanStatus } from './generated/desktop';
export type { ListingOutcomes, OutcomeGroup } from './generated/desktop';
export type { ItemText } from './generated/desktop';
export { AUTO_SCAN_CADENCE_CHOICES, APP_ICON_COLOURS, MAX_WATCHES, OVERLAY_CARD_SCALE_MAX, OVERLAY_CARD_SCALE_MIN } from './generated/desktop';
import type { AutoScanSettings, AutoScanStatus, NotificationContent, AppIconOutcome, ItemText } from './generated/desktop';
import type { APP_ICON_COLOURS } from './generated/desktop';
import type { DiagnosticsCapability } from './diagnostics';
export type { AppIconOutcome } from './generated/desktop';
/**
 * Trade presence: the user's warframe.market status. Generated from the Rust
 * wire contract, like the automatic-scan settings.
 */
export type { PresenceChoice, PresenceSettings, PresenceStatus } from './generated/desktop';
export { PRESENCE_KEEP_FOR_CHOICES } from './generated/desktop';
import type { PresenceChoice, PresenceSettings, PresenceStatus } from './generated/desktop';
/** A colour the native side can draw the window and tray icons in. */
export type AppIconColour = (typeof APP_ICON_COLOURS)[number];

export interface MarketCapability {
  loadCachedMarket(): Promise<Market | null>;
  refreshMarket(): Promise<MarketRefreshResult>;
  loadHistory(): Promise<History | null>;
}

export interface InventoryCapability {
  health(timeoutMs?: number): Promise<PingResponse>;
  fetchInventory(): Promise<{ data: import('./data').Inventory; snapshotId: number | null }>;
}

export interface OrderCapability {
  cancelPlan(): Promise<void>;
  submitPlan(items: PlanItemInput[]): Promise<PlanResponse>;
  getPendingPlan(): Promise<PendingPlan | null>;
  resumePendingPlan(): Promise<PlanResponse>;
  discardPendingPlan(): Promise<unknown>;
  fetchOrders(): Promise<import('./generated/desktop').OwnOrder[]>;
  updateOrder(orderId: string, patch: OrderPatch): Promise<unknown>;
  deleteOrder(orderId: string): Promise<unknown>;
  /** The one-click fix for a listing's quantity verdict: deletes a listing of
   *  nothing owned, else lowers it to `suggested`. Native judges the verdict
   *  again on a fresh read first and rejects with `verdict_changed` when it
   *  no longer stands. */
  applyQuantityFix(orderId: string, kind: import('./generated/desktop').QuantityKind, suggested: number): Promise<unknown>;
  bulkVisibility(orderIds: string[], visible: boolean): Promise<{ results: ItemResult[] }>;
}

export interface OverlayCapability {
  getOverlaySettings(): Promise<OverlaySettings>;
  updateOverlaySettings(settings: OverlaySettings): Promise<OverlaySettings>;
  overlayStatus(): Promise<OverlayStatus>;
  setupOverlayCapture(): Promise<OverlayStatus>;
  previewRelicOverlay(): Promise<void>;
  scanOverlayNow(): Promise<void>;
  openOverlayDiagnostics(): Promise<void>;
  clearOverlayDiagnostics(): Promise<void>;
}

export interface AutoScanCapability {
  getAutoScanSettings(): Promise<AutoScanSettings>;
  updateAutoScanSettings(settings: AutoScanSettings): Promise<AutoScanSettings>;
  autoScanStatus(): Promise<AutoScanStatus>;
  /**
   * Suspend automatic scanning while an interactive listing flow is open. A
   * background scan records a new snapshot, and a listing submit is rejected
   * unless it names the latest one.
   */
  setAutoScanHold(hold: boolean): Promise<void>;
}

export interface PresenceCapability {
  presenceStatus(): Promise<PresenceStatus>;
  /** Resolves once warframe.market has committed the status. */
  setPresence(status: PresenceChoice): Promise<PresenceStatus>;
  updatePresenceSettings(settings: PresenceSettings): Promise<PresenceSettings>;
  /** Resume following the game now instead of at the next game session. */
  followGameNow(): Promise<void>;
}

export interface ItemTextCapability {
  /** Null when the host lists no text for the item or cannot be reached. */
  itemText(slug: string): Promise<ItemText | null>;
}

export interface ClipboardCapability {
  /** Copies from the native side: the webview refuses a copy that a controller press started. */
  copyText(text: string): Promise<void>;
}

export interface SavedReport { folder: string; picture: string | null; text: string }
/** An open issue by number and the day it was opened (YYYY-MM-DD, or empty). */
export interface OpenIssue { number: number; opened: string }
/** Open "price looks wrong" issues by item slug, as the site publishes them. */
export interface OpenReports { generated: string; items: Record<string, OpenIssue[]> }

/** A reviewed report as the private inbox takes it (docs/feedback-inbox.md). */
export interface PrivateReport {
  v: 1;
  /** Made once per report and kept across resends, so sending again never duplicates it. */
  ref: string;
  kind: 'wrong' | 'broke' | 'confusing' | 'idea';
  surface: 'desktop' | 'website';
  version: string;
  os: string | null;
  item: string | null;
  text: string;
  contact: string | null;
  picture: string | null;
}

export interface SendAnswer {
  status: number;
  /** The inbox had no room for the picture, so `status` answers the report without it. */
  pictureLeftOut: boolean;
}

export interface ReportCapability {
  /** A PNG of this window as it looks now. */
  captureReportPicture(): Promise<ArrayBuffer>;
  /** Puts a reviewed PNG on the clipboard, for pasting into the GitHub issue. */
  copyReportPicture(pngBase64: string): Promise<void>;
  saveReport(report: { date: string; subject: string; text: string; pngBase64: string | null }): Promise<SavedReport>;
  /** Sends to the maintainer's private inbox. Rejects when no answer came. */
  sendReport(report: PrivateReport): Promise<SendAnswer>;
  showSavedReports(): Promise<void>;
  /** Open price reports by item; empty when the list cannot be read. */
  openReports(): Promise<OpenReports>;
}

export interface AppIconCapability {
  /** Sets the window and tray icons now and on every later launch. */
  setAppIcon(colour: AppIconColour): Promise<AppIconOutcome>;
}

interface UsageCapability {
  getUsagePreferences(): Promise<import('./usage').UsagePreferences>;
  setUsagePreferences(enabled: boolean): Promise<import('./usage').UsagePreferences>;
}

interface PriceReportCapability {
  getPriceReportPreferences(): Promise<import('./price-reports').PriceReportPreferences>;
  setPriceReportPreferences(enabled: boolean): Promise<import('./price-reports').PriceReportPreferences>;
  /** Deletes this install's reports from the weeks the service still holds raw. */
  erasePriceReports(): Promise<void>;
  /** Extends an existing consent to riven sales from now on. */
  includeRivenSales(): Promise<import('./price-reports').PriceReportPreferences>;
}

export interface DesktopCapabilities extends DiagnosticsCapability, UsageCapability, PriceReportCapability, MarketCapability, InventoryCapability, OrderCapability, OverlayCapability, AutoScanCapability, PresenceCapability, AppIconCapability, ItemTextCapability, ClipboardCapability, ReportCapability { }

// `withGlobalTauri: true` injects `window.__TAURI__` (the public API surface,
// with `.core.invoke`); `__TAURI_INTERNALS__` is the lower-level object the
// runtime sniff keys off. Prefer the public core.invoke, fall back to the
// internals shim.
export type TauriInvoke = <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;

// Desktop-only WFM auth ops.
// Not on the DesktopCapabilities interface: the hosted build has no login surface, so
// these are reachable only from desktop-gated UI. Secrets flow webview → Rust
// exactly once per call and are never returned.

export interface DesktopWfmStatus {
  /** An encrypted login envelope exists on disk. */
  logged_in: boolean;
  /** The desktop process holds the decrypted JWT in memory. */
  unlocked: boolean;
}

// Live top-of-book prices (desktop only; public WFM v2 endpoint).

export interface LiveTopQuery {
  slug: string;
  rank?: number | null;
  subtype?: string | null;
}

export interface LiveTop {
  slug: string;
  rank?: number | null;
  subtype?: string | null;
  /** ≤5 best online asks, cheapest first. */
  sells: number[];
  /** ≤5 best online bids, highest first. */
  buys: number[];
  low_sell: number | null;
  top_buy: number | null;
  /** Your own order on this tier, if the desktop knew your username and it was
   *  among the top ≤5 - excluded from `sells`/`buys`, so `low_sell` is the
   *  best ask that is NOT yours. */
  own_ask?: number | null;
  own_bid?: number | null;
  /** In-game name of whoever holds `low_sell` / `top_buy`. */
  low_sell_by?: string | null;
  top_buy_by?: string | null;
  /** Set when this one lookup failed; the row simply has no live data. */
  error?: string | null;
  buyer_book?: {
    orders: BuyerOrder[];
    own_orders_excluded: boolean;
    observed_at: string | null;
  } | null;
}

export interface BuyerOrder {
  id: string;
  user_id: string;
  name: string;
  user_slug: string;
  status: string;
  platform: string;
  crossplay: boolean;
  quantity: number;
  per_trade: number;
  /** Total price for one complete lot. */
  platinum: number;
}

// Riven auction comps (desktop only; WFM v1 auctions search).

export interface RivenAuctionAttribute {
  url_name: string;
  value: number;
  positive: boolean;
}

/** Narrows a comps search to auctions carrying every listed stat with that
 *  sign. At most three positive and one negative, as on WFM's own form. */
export interface RivenStatFilter {
  positive: string[];
  negative: string[];
}

export interface RivenAuction {
  id: string;
  /** The buyout. Bid-only auctions name no price and are not returned. */
  price: number;
  buyout_price: number | null;
  starting_price: number;
  top_bid: number | null;
  is_direct_sell: boolean;
  owner: string | null;
  owner_status: string | null;
  mod_rank: number;
  mastery_level: number;
  re_rolls: number;
  polarity: string | null;
  /** WFM's own instants for the auction, verbatim. Null when WFM omits or
   *  malforms them - an unknown age is never rendered as a fresh listing. */
  created: string | null;
  updated: string | null;
  name: string | null;
  platform: string | null;
  attributes: RivenAuctionAttribute[];
}

// Price watches (desktop only).

export interface Watch {
  id: number;
  slug: string;
  name: string;
  subtype: string | null;
  rank: number | null;
  /** 'sell' = fires when the lowest other ask ≤ threshold; 'buy' = when the highest other bid ≥ threshold. */
  side: 'sell' | 'buy';
  threshold: number;
  created_at: string;
  last_price: number | null;
  /** Unix seconds. */
  last_checked_at: number | null;
  /** Unix seconds. */
  last_fired_at: number | null;
}

export interface NewWatch {
  slug: string;
  name: string;
  subtype?: string | null;
  rank?: number | null;
  side: 'sell' | 'buy';
  threshold: number;
}

export type { WatchOutcome, WatchOffer, GameNotice } from './generated/desktop';
export { IN_GAME_CATEGORIES, WATCH_OFFER_FRESH_SECS } from './generated/desktop';

// Trade ledger (desktop only; EE.log detection).

export interface TradeItem {
  name: string;
  qty: number;
  direction: 'given' | 'received';
}

export interface TradeRow {
  id: number;
  /** Unix seconds. */
  at: number;
  partner: string;
  kind: 'sale' | 'purchase' | 'trade';
  plat: number;
  items: TradeItem[];
  log_stamp: string | null;
  /** A WFM listing was adjusted for one of this trade's lines, at the sale or after a scan. */
  wfm_closed: boolean;
  /** The user's correction of how the trade is read; the fields above stay as logged. */
  reading: TradeReading | null;
}

export interface EeLogStatus {
  /** EE.log path being tailed, or null when the game's log wasn't found. */
  path: string | null;
  auto_close: boolean;
  /**
   * Whether completed trades are being recorded right now. Read from native
   * memory rather than the database, so it stays answerable when the database is
   * what broke. `paused` carries why, because the two reasons need different
   * next steps from the user.
   */
  recording: EeLogRecording;
  /** The game's language as a warframe.market code, from the head of EE.log;
   *  null when the log is missing or its language has no reward names. */
  game_language: string | null;
}

export type EeLogRecording =
  | 'off'
  | 'recording'
  | { paused: { ledger: { error: string } } | { log: { error: string } } };

export interface TradeDetected {
  id: number;
  trade: { partner: string; kind: TradeRow['kind']; plat: number; items: TradeItem[]; log_stamp: string | null };
  /** [item name, new listing quantity (0 = deleted)] */
  adjusted: Array<[string, number]>;
}

export type NotificationCategory = typeof NOTIFICATION_CATEGORIES[number];

export type NotificationTarget = 'sell' | 'orders' | 'ledger' | 'watches' | 'baro' | 'routines';

export interface NotificationEntry {
  id: number; category: NotificationCategory; title: string; body: string;
  target: NotificationTarget; created_at: number; read: boolean;
  delivery: 'pending' | 'sent' | 'failed' | 'inbox_only' | 'in_game';
  content?: NotificationContent | null;
}

export interface NotificationPreferences {
  popups: boolean;
  /** `in_game` only takes effect for IN_GAME_CATEGORIES. */
  categories: Record<NotificationCategory, { enabled: boolean; native: boolean; in_game: boolean }>;
  /** Copy a notification's ready whisper when its card shows in game. */
  copy_whisper: boolean;
}

export const NOTIFICATION_CATEGORIES = ['trades', 'watches', 'baro', 'calendar', 'digest', 'announcements'] as const;
