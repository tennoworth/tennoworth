import { DesktopCmdError } from '../contracts/errors';
import type { PingResponse, PlanItemInput, OrderPatch, PendingPlan, PlanResponse, ItemResult, Market, OverlaySettings, OverlayStatus } from '../contracts/data';
import { historyProblem, type History } from '../domain/history';
import { isMarket } from '../domain/market';
import type { MarketRefreshResult, DesktopCapabilities, DesktopWfmStatus, LiveTopQuery, LiveTop, RivenAuction, RivenStatFilter, Watch, NewWatch, WatchOutcome, TradeRow, EeLogStatus, LedgerSummary, ListingOutcomes, NotificationEntry, NotificationPreferences, AutoScanSettings, AutoScanStatus, AppIconColour, ItemText, AppIconOutcome, PresenceChoice, PresenceSettings, PresenceStatus, WatchOffer, GameNotice, SavedReport, OpenReports } from '../contracts/desktop';
import { resolveInvoke, rethrowInvoke } from './runtime';

export async function desktopAnnouncements(): Promise<import('../contracts/generated/desktop').AnnouncementFeed | null> {
  return resolveInvoke()('get_announcements');
}

/**
 * The Rust struct both scan paths deliver: the `scan_inventory` response and
 * the `inventory-scanned` event payload. Field names match its serde output.
 */
export interface ScanPayload {
  inventory: string;
  snapshot_id: number | null;
}

/**
 * Validate a scan's identity and parse its inventory. Shared by the command
 * response and the background-scan event so an unattributable snapshot cannot
 * reach the inventory state by either route.
 */
export function parseScanPayload(result: ScanPayload): { data: import('../contracts/data').Inventory; snapshotId: number | null } {
  if (result.snapshot_id != null && (!Number.isSafeInteger(result.snapshot_id) || result.snapshot_id <= 0)) throw new Error('Invalid inventory scan identity. Scan again.');
  return { data: JSON.parse(result.inventory), snapshotId: result.snapshot_id };
}

/** Encrypt a snapshot payload JSON string for export (native PBKDF2/AES-GCM). */
export async function desktopEncryptSnapshot(payloadJson: string, passphrase: string): Promise<import('../contracts/encrypted-snapshot').EncryptedBlob> {
  try { return await resolveInvoke()('encrypt_snapshot', { payloadJson, passphrase }); } catch (error) { return rethrowInvoke(error); }
}

/** Decrypt an exported snapshot envelope JSON string (native PBKDF2/AES-GCM). */
export async function desktopDecryptSnapshot(blobJson: string, passphrase: string): Promise<string> {
  try { return await resolveInvoke()('decrypt_snapshot', { blobJson, passphrase }); } catch (error) { return rethrowInvoke(error); }
}

export async function desktopProtectionState(inventory: import('../contracts/protection').ProtectionInventory): Promise<import('../contracts/protection').HoldingsRead> {
  try { return await resolveInvoke()('protection_state', { inventory }); } catch (error) { return rethrowInvoke(error); }
}

/** Saves the Keep editor's rules and its copies of every item together; null leaves that part as stored. */
export async function desktopSaveProtectionPlan(plan: import('../contracts/protection').ProtectionPlan | null, keepCopies: number | null): Promise<void> {
  try { await resolveInvoke()('save_protection_plan', { plan, keepCopies }); } catch (error) { rethrowInvoke(error); }
}

/** The saved keep settings as the Keep editor opens on them; null marks one that cannot be read. */
export async function desktopKeepSettings(): Promise<import('../contracts/protection').KeepSettings> {
  try { return await resolveInvoke()('get_keep_settings'); } catch (error) { return rethrowInvoke(error); }
}

/** The global keep-copies count; rejects with the reason a stored one is unreadable. */
export async function desktopKeepCopies(): Promise<number> {
  try { return await resolveInvoke()<number>('get_keep_copies'); } catch (error) { return rethrowInvoke(error); }
}

export async function desktopSetKeepCopies(count: number): Promise<number> {
  try { return await resolveInvoke()<number>('set_keep_copies', { count }); } catch (error) { return rethrowInvoke(error); }
}

/** Native operations preserve command error codes for authentication routing. */
export class TauriTransport implements DesktopCapabilities {
  async getDiagnostics(): Promise<import('../contracts/diagnostics').ProblemHistory> { return resolveInvoke()('get_diagnostics'); }
  async setDiagnosticsEnabled(enabled: boolean): Promise<import('../contracts/diagnostics').ProblemHistory> { return resolveInvoke()('set_diagnostics_enabled', { enabled }); }
  async componentStates(): Promise<import('../contracts/diagnostics').ComponentStates> { return resolveInvoke()('component_states'); }
  async takeCrashNotice(): Promise<boolean> { return resolveInvoke()('take_crash_notice'); }
  async clearDiagnostics(): Promise<import('../contracts/diagnostics').ProblemHistory> { return resolveInvoke()('clear_diagnostics'); }
  async getUsagePreferences(): Promise<import('../contracts/usage').UsagePreferences> { return resolveInvoke()('get_usage_preferences'); }
  async setUsagePreferences(enabled: boolean): Promise<import('../contracts/usage').UsagePreferences> { return resolveInvoke()('set_usage_preferences', { enabled }); }
  async getPriceReportPreferences(): Promise<import('../contracts/price-reports').PriceReportPreferences> { return resolveInvoke()('get_price_report_preferences'); }
  async setPriceReportPreferences(enabled: boolean): Promise<import('../contracts/price-reports').PriceReportPreferences> { return resolveInvoke()('set_price_report_preferences', { enabled }); }
  async erasePriceReports(): Promise<void> { await resolveInvoke()('erase_price_reports'); }
  async includeRivenSales(): Promise<import('../contracts/price-reports').PriceReportPreferences> { return resolveInvoke()('include_riven_sales'); }
  private activePlanRequest: string | null = null;
  async getOverlaySettings(): Promise<OverlaySettings> {
    return await resolveInvoke()<OverlaySettings>('get_overlay_settings');
  }

  async updateOverlaySettings(settings: OverlaySettings): Promise<OverlaySettings> {
    return await resolveInvoke()<OverlaySettings>('update_overlay_settings', { settings });
  }

  async overlayStatus(): Promise<OverlayStatus> {
    return await resolveInvoke()<OverlayStatus>('overlay_status');
  }

  async getAutoScanSettings(): Promise<AutoScanSettings> {
    return await resolveInvoke()<AutoScanSettings>('get_auto_scan_settings');
  }

  async updateAutoScanSettings(settings: AutoScanSettings): Promise<AutoScanSettings> {
    return await resolveInvoke()<AutoScanSettings>('update_auto_scan_settings', { settings });
  }

  async autoScanStatus(): Promise<AutoScanStatus> {
    return await resolveInvoke()<AutoScanStatus>('auto_scan_status');
  }

  async setAutoScanHold(hold: boolean): Promise<void> {
    await resolveInvoke()<void>('set_auto_scan_hold', { hold });
  }

  async presenceStatus(): Promise<PresenceStatus> {
    return await resolveInvoke()<PresenceStatus>('presence_status');
  }

  async setPresence(status: PresenceChoice): Promise<PresenceStatus> {
    try { return await resolveInvoke()<PresenceStatus>('set_presence', { status }); } catch (error) { return rethrowInvoke(error); }
  }

  async updatePresenceSettings(settings: PresenceSettings): Promise<PresenceSettings> {
    try { return await resolveInvoke()<PresenceSettings>('update_presence_settings', { settings }); } catch (error) { return rethrowInvoke(error); }
  }

  async followGameNow(): Promise<void> {
    await resolveInvoke()<void>('follow_game_now');
  }

  async itemText(slug: string): Promise<ItemText | null> {
    return await resolveInvoke()<ItemText | null>('item_text', { slug });
  }

  async copyText(text: string): Promise<void> {
    await resolveInvoke()<void>('copy_text', { text });
  }

  async captureReportPicture(): Promise<ArrayBuffer> {
    return await resolveInvoke()<ArrayBuffer>('capture_report_picture');
  }

  async copyReportPicture(pngBase64: string): Promise<void> {
    await resolveInvoke()<void>('copy_report_picture', { pngBase64 });
  }

  async saveReport(report: { date: string; subject: string; text: string; pngBase64: string | null }): Promise<SavedReport> {
    return await resolveInvoke()<SavedReport>('save_report', report);
  }

  async showSavedReports(): Promise<void> {
    await resolveInvoke()<void>('show_saved_reports');
  }

  async openReports(): Promise<OpenReports> {
    return await resolveInvoke()<OpenReports>('open_reports');
  }

  async setAppIcon(colour: AppIconColour): Promise<AppIconOutcome> {
    return await resolveInvoke()<AppIconOutcome>('set_app_icon', { colour });
  }

  async setupOverlayCapture(): Promise<OverlayStatus> {
    return await resolveInvoke()<OverlayStatus>('setup_overlay_capture');
  }

  async previewRelicOverlay(): Promise<void> {
    await resolveInvoke()<void>('preview_relic_overlay');
  }

  async scanOverlayNow(): Promise<void> {
    await resolveInvoke()<void>('scan_overlay_now');
  }
  async openOverlayDiagnostics(): Promise<void> {
    await resolveInvoke()<void>('open_overlay_diagnostics');
  }
  async clearOverlayDiagnostics(): Promise<void> {
    await resolveInvoke()<void>('clear_overlay_diagnostics');
  }

  async health(): Promise<PingResponse> {
    return await resolveInvoke()<PingResponse>('health');
  }

  async fetchInventory(): Promise<{ data: import('../contracts/data').Inventory; snapshotId: number | null }> {
    try {
      return parseScanPayload(await resolveInvoke()<ScanPayload>('scan_inventory'));
    } catch (error) {
      return rethrowInvoke(error);
    }
  }

  // The `cached_market` command returns the raw cached body (or null). Parse it
  // here; a corrupt or contract-breaking cache reads as "no cache" so the caller
  // falls back to the bundled floor rather than crashing the boot or adopting a
  // future stamp that no later refresh could replace.
  async loadCachedMarket(): Promise<Market | null> {
    const raw = await resolveInvoke()<string | null>('cached_market');
    if (!raw) return null;
    try {
      const market: unknown = JSON.parse(raw);
      return isMarket(market) ? market : null;
    } catch {
      return null;
    }
  }

  // The Rust command swallows all network/HTTP failures and returns a no-op
  // RefreshResult, so this rejects only on a genuine IPC fault. `body` is
  // present only when `updated`; parse it into the Market to swap in.
  async refreshMarket(): Promise<MarketRefreshResult> {
    let r: { updated: boolean; updated_at: string | null; etag: string | null; body: string | null };
    try {
      r = await resolveInvoke()('refresh_market');
    } catch (error) {
      return rethrowInvoke(error);
    }
    const parsed: unknown = r.updated && r.body ? JSON.parse(r.body) : undefined;
    const market = isMarket(parsed) ? parsed : undefined;
    return { updated: !!r.updated && market !== undefined, updatedAt: r.updated_at ?? null, etag: r.etag ?? null, market };
  }

  // Cached copy first (instant), then the conditional refresh; a refreshed
  // body wins. Both are Rust-side; the webview never fetches third-party.
  async loadHistory(): Promise<History | null> {
    const usable = (raw: string, from: string): History | null => {
      const h: unknown = JSON.parse(raw);
      const problem = historyProblem(h);
      if (problem === null) return h as History;
      // A document the contract rejects is otherwise indistinguishable from one
      // never downloaded, so say which field failed.
      console.warn(`history.json from the ${from} rejected: ${problem}`);
      return null;
    };
    const cached = async (): Promise<History | null> => {
      try {
        const raw = await resolveInvoke()<string | null>('cached_history');
        return raw ? usable(raw, 'cache') : null;
      } catch {
        return null; // corrupt/absent cache → refresh decides
      }
    };
    let best = await cached();
    try {
      const r = await resolveInvoke()<{ updated: boolean; updated_at?: string | null; body: string | null }>('refresh_history');
      if (r.updated && r.body) best = usable(r.body, 'refresh') ?? best;
      // The app refreshes the file itself too, so the copy this refresh found
      // current can be newer than the one read above.
      else if (r.updated_at && r.updated_at !== best?.generated_at) best = await cached() ?? best;
    } catch {
      // IPC fault: keep whatever the cache gave us
    }
    return best;
  }

  async cancelPlan(): Promise<void> {
    const requestId = this.activePlanRequest;
    if (!requestId) return;
    try { await resolveInvoke()('cancel_plan', { requestId }); } catch (error) { rethrowInvoke(error); }
  }
  async submitPlan(items: PlanItemInput[]): Promise<PlanResponse> {
    return this.runPlan('submit_plan', { items });
  }
  private async runPlan(command: string, args: Record<string, unknown> = {}): Promise<PlanResponse> {
    if (this.activePlanRequest) throw new DesktopCmdError('busy', 'A listing request is already running.');
    const requestId = crypto.randomUUID();
    this.activePlanRequest = requestId;
    try { return await resolveInvoke()<PlanResponse>(command, { ...args, requestId }); }
    catch (error) { return rethrowInvoke(error); }
    finally { if (this.activePlanRequest === requestId) this.activePlanRequest = null; }
  }
  // The command returns Option<PendingPlan> - null when there's nothing
  // queued, matching the HTTP path's 404 → null normalization.
  async getPendingPlan(): Promise<PendingPlan | null> {
    try {
      return await resolveInvoke()<PendingPlan | null>('get_pending_plan');
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async resumePendingPlan(): Promise<PlanResponse> {
    return this.runPlan('resume_pending_plan');
  }
  async discardPendingPlan(): Promise<unknown> {
    try {
      return await resolveInvoke()<null>('discard_pending_plan');
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async fetchOrders(): Promise<import('../contracts/generated/desktop').OwnOrders> {
    try {
      return await resolveInvoke()<import('../contracts/generated/desktop').OwnOrders>('fetch_orders');
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async updateOrder(orderId: string, patch: OrderPatch): Promise<unknown> {
    try {
      return await resolveInvoke()<unknown>('update_order', { orderId, patch });
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async applyQuantityFix(orderId: string, kind: import('../contracts/generated/desktop').QuantityKind, suggested: number): Promise<unknown> {
    try {
      return await resolveInvoke()<unknown>('apply_quantity_fix', { orderId, kind, suggested });
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async deleteOrder(orderId: string): Promise<unknown> {
    try {
      return await resolveInvoke()<null>('delete_order', { orderId });
    } catch (e) {
      rethrowInvoke(e);
    }
  }
  async bulkVisibility(orderIds: string[], visible: boolean): Promise<{ results: ItemResult[] }> {
    try {
      const results = await resolveInvoke()<ItemResult[]>('bulk_visibility', { orderIds, visible });
      return { results };
    } catch (e) {
      rethrowInvoke(e);
    }
  }
}

export async function desktopWfmStatus(): Promise<DesktopWfmStatus> {
  try {
    return await resolveInvoke()<DesktopWfmStatus>('wfm_auth_status');
  } catch (e) {
    rethrowInvoke(e);
  }
}

export async function desktopWfmLogout(): Promise<void> {
  try {
    await resolveInvoke()<null>('wfm_logout');
  } catch (e) {
    rethrowInvoke(e);
  }
}

/**
 * Opens warframe.market's own sign-in page in a native window and resolves
 * once the user has signed in there; the WFM password never passes through
 * the app. Rejects with code `cancelled` when that window is closed.
 */
export async function desktopWfmLogin(platform: string): Promise<void> {
  try {
    await resolveInvoke()<null>('wfm_login', { platform });
  } catch (e) {
    rethrowInvoke(e);
  }
}

/** Fallback sign-in: the JWT cookie value copied from the user's own browser. */
export async function desktopWfmLoginWithToken(token: string, platform: string): Promise<void> {
  try {
    await resolveInvoke()<null>('wfm_login_with_token', { token, platform });
  } catch (e) {
    rethrowInvoke(e);
  }
}

export async function desktopWfmLoginCancel(): Promise<void> {
  try {
    await resolveInvoke()<null>('wfm_login_cancel');
  } catch (e) {
    rethrowInvoke(e);
  }
}

/**
 * Opens the saved sign-in with the key this device kept. Rejects with
 * `needs_login` when it can no longer open, `keyring_unavailable` when the
 * key store did not answer, `key_file_unreadable` when only the key file failed.
 */
export async function desktopWfmUnlock(): Promise<void> {
  try {
    await resolveInvoke()<null>('unlock_jwt');
  } catch (e) {
    rethrowInvoke(e);
  }
}

/**
 * Exact-tier live asks/bids for up to 100 items, paced at WFM's 3 req/s
 * (≈17 s per 50) - listen on `LIVE_TOP_PROGRESS_EVENT` for
 * `{request_id,done,total}`, emitted only when a `requestId` is given.
 */
export async function desktopLiveTopPrices(queries: LiveTopQuery[], requestId?: number): Promise<LiveTop[]> {
  try {
    return await resolveInvoke()<LiveTop[]>('live_top_prices', { queries, requestId: requestId ?? null });
  } catch (e) {
    rethrowInvoke(e);
  }
}

/**
 * The ≤20 cheapest buyouts for one weapon's rivens, optionally only rolls
 * sharing `stats`, from WFM's v1 auctions search. The desktop paces calls
 * through its shared 10/min auction gate, so rapid "Show comps" clicks queue
 * politely instead of tripping WFM.
 */
export async function desktopRivenComps(weapon: string, stats: RivenStatFilter | null = null): Promise<RivenAuction[]> {
  try {
    return await resolveInvoke()<RivenAuction[]>('riven_comps', { weapon, stats });
  } catch (e) {
    rethrowInvoke(e);
  }
}

export async function desktopPriceSharing(): Promise<import('../contracts/price-reports').PriceReportPreferences> {
  try { return await resolveInvoke()('get_price_report_preferences'); } catch (e) { rethrowInvoke(e); }
}

/** This install's ratings of the roll guide this week, one per weapon. */
export async function desktopRollVotes(): Promise<import('../contracts/price-reports').RollVote[]> {
  try { return await resolveInvoke()('get_roll_votes'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopSendRollVote(vote: import('../contracts/price-reports').RollVote): Promise<import('../contracts/price-reports').RollVote[]> {
  try { return await resolveInvoke()('send_roll_vote', { vote }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopCommunityRivenPrices(): Promise<import('../contracts/price-reports').CommunityRivenPrice[]> {
  try { return await resolveInvoke()('community_riven_prices'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopListWatches(): Promise<Watch[]> {
  try { return await resolveInvoke()<Watch[]>('list_watches'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopAddWatch(watch: NewWatch): Promise<Watch[]> {
  try { return await resolveInvoke()<Watch[]>('add_watch', { watch }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopDeleteWatch(id: number): Promise<Watch[]> {
  try { return await resolveInvoke()<Watch[]>('delete_watch', { id }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopCheckWatchesNow(): Promise<WatchOutcome[]> {
  try { return await resolveInvoke()<WatchOutcome[]>('check_watches_now'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopListTrades(limit?: number): Promise<TradeRow[]> {
  try { return await resolveInvoke()<TradeRow[]>('list_trades', { limit: limit ?? null }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopLedgerSummary(bounds: number[], sets: import('../contracts/generated/web').LedgerSet[]): Promise<LedgerSummary> {
  try { return await resolveInvoke()<LedgerSummary>('ledger_summary', { bounds, sets }); } catch (e) { rethrowInvoke(e); }
}

/** Every own order's verdict for the latest scan, and how far the app
 *  vouches for that scan. */
export async function desktopOrderVerdicts(): Promise<import('../contracts/generated/desktop').OrderVerdicts> {
  try { return await resolveInvoke()<import('../contracts/generated/desktop').OrderVerdicts>('order_verdicts'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopSetTradeReading(id: number, reading: import('../contracts/generated/web').TradeReading | null): Promise<void> {
  try { await resolveInvoke()('set_trade_reading', { id, reading }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopListingOutcomes(): Promise<ListingOutcomes> {
  try { return await resolveInvoke()<ListingOutcomes>('listing_outcomes'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopSetListingOutcomes(enabled: boolean): Promise<void> {
  try { await resolveInvoke()('set_listing_outcomes', { enabled }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopSetAutoClose(enabled: boolean): Promise<void> {
  try { await resolveInvoke()('set_auto_close', { enabled }); } catch (e) { rethrowInvoke(e); }
}

export async function desktopEelogStatus(): Promise<EeLogStatus> {
  try { return await resolveInvoke()<EeLogStatus>('eelog_status'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopTradeSessionState(): Promise<import('../contracts/data').TradeSessionState> {
  try { return await resolveInvoke()<import('../contracts/data').TradeSessionState>('trade_session_state'); }
  catch (e) { rethrowInvoke(e); }
}

export async function desktopNotifications(): Promise<NotificationEntry[]> {
  return resolveInvoke()<NotificationEntry[]>('list_notifications');
}

export async function desktopReadNotifications(id: number | null = null): Promise<void> {
  return resolveInvoke()<void>('mark_notifications_read', { id });
}

export async function desktopClearNotifications(): Promise<void> {
  return resolveInvoke()<void>('clear_notifications');
}

export async function desktopNotificationPreferences(): Promise<NotificationPreferences> {
  return resolveInvoke()<NotificationPreferences>('get_notification_preferences');
}

export async function desktopSaveNotificationPreferences(preferences: NotificationPreferences): Promise<NotificationPreferences> {
  return resolveInvoke()<NotificationPreferences>('set_notification_preferences', { preferences });
}

export async function desktopTestNotification(): Promise<string> {
  return resolveInvoke()<string>('test_notification');
}

export async function currentOverlayResult(): Promise<import('../contracts/data').RelicOverlayResult | null> {
  return resolveInvoke()<import('../contracts/data').RelicOverlayResult | null>('current_overlay_result');
}

export async function currentGameNotice(): Promise<GameNotice | null> {
  return resolveInvoke()<GameNotice | null>('current_game_notice');
}

export async function desktopLatestWatchOffer(): Promise<WatchOffer | null> {
  try { return await resolveInvoke()<WatchOffer | null>('latest_watch_offer'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopDismissWatchOffer(): Promise<void> {
  try { await resolveInvoke()<void>('dismiss_watch_offer'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopCopyWatchWhisper(): Promise<void> {
  try { await resolveInvoke()<void>('copy_watch_whisper'); } catch (e) { rethrowInvoke(e); }
}

/** At most one warframe.market request per offer; Rust answers repeats from memory. */
export async function desktopRecheckWatchOffer(): Promise<WatchOffer | null> {
  try { return await resolveInvoke()<WatchOffer | null>('recheck_watch_offer'); } catch (e) { rethrowInvoke(e); }
}

export async function desktopAccessStatus(): Promise<import('../contracts/generated/desktop').AccessStatus> {
  try { return await resolveInvoke()('wfm_access_status'); } catch (error) { return rethrowInvoke(error); }
}
