import type { DesktopWfmStatus, LiveTopQuery, LiveTop, RivenAuction, RivenStatFilter, Watch, NewWatch, WatchOutcome, TradeRow, EeLogStatus, NotificationEntry, NotificationPreferences, LedgerSummary, ListingOutcomes } from './desktop';
import type { UpdateNotesServices, UpdateProgress, UpdateStatus } from './update';
import type { EncryptedBlob } from './encrypted-snapshot';
import type { BaroStock, Inventory, Market, OwnedRecord } from './data';
import type { Catalogs } from './catalogs';
import type { SessionCandidate, SessionPlan } from '../domain/trade-session';
import type { BuildPath, BuildPlan, DucatPlan, RecipeEntry, RelicPlanEntry, ScrapCandidate, SetPart, SetReco, CompleteSet } from './generated/domain';
import type { AdviceAnswer, SessionRequest, ScoredInventoryFact } from './generated/domain';
import type { LedgerSet, TradeReading } from './generated/web';
export const DESKTOP_CONTEXT = 'tennoworth.desktop';
export interface DesktopServices extends UpdateNotesServices {
  desktopAccessStatus(): Promise<import('./generated/desktop').AccessStatus>;
  normalizeInventoryNative(data: Inventory, catalogs: Catalogs, market: Market): Promise<{ owned: Map<string, OwnedRecord>; unresolved: Record<string, number>; flatCount: number }>;
  scoreInventoryNative(owned: Map<string, OwnedRecord>, market: Market, reserveCopies: number, sparesOnly: boolean, availability?: ReadonlyMap<string, number>): Promise<Map<string, ScoredInventoryFact>>;
  evaluateAdvisor(request: { slugs: string[]; snapshot: string }): Promise<AdviceAnswer>;
  evaluateTradeSession(request: Omit<SessionRequest, 'candidates'> & { candidates: SessionCandidate[] }): Promise<SessionPlan>;
  relicPlan(owned: Map<string, OwnedRecord> | null, market: Market | null, limit?: number): Promise<RelicPlanEntry[]>;
  setRecos(owned: Map<string, OwnedRecord> | null, market: Market | null, limit?: number): Promise<SetReco[]>;
  completeSets(owned: Map<string, OwnedRecord> | null, market: Market | null): Promise<CompleteSet[]>;
  baroValue(stock: BaroStock[], market: Market | null, owned: Map<string, OwnedRecord> | null): Promise<import('./generated/domain').BaroValue>;
  ducatPlan(owned: Map<string, OwnedRecord> | null, market: Market | null, target: number, availability?: ReadonlyMap<string, number>): Promise<{ candidates: ScrapCandidate[]; plan: DucatPlan }>;
  buildPlan(setSlug: string, setName: string, parts: SetPart[], market: Market | null, owned: Map<string, OwnedRecord> | null, recipes: Record<string, RecipeEntry> | null | undefined): Promise<{ plan: BuildPlan; cheapest: BuildPath | null }>;
  desktopProtectionState(inventory: import('./protection').ProtectionInventory): Promise<import('./protection').HoldingsRead>;
  desktopSaveProtectionPlan(plan: import('./protection').ProtectionPlan | null, keepCopies: number | null): Promise<void>;
  desktopKeepSettings(): Promise<import('./protection').KeepSettings>;
  desktopKeepCopies(): Promise<number>;
  desktopSetKeepCopies(count: number): Promise<number>;
  desktopOpenExternalUrl(url: string): Promise<boolean>;
  updateDiagnostics(): { operation: string; status: string; error: string | null } | null;
  updateStatus(): Promise<UpdateStatus>;
  checkUpdate(): Promise<UpdateStatus>;
  installUpdate(): Promise<void>;
  restartApp(): Promise<void>;
  onUpdateAvailable(cb: (s: UpdateStatus) => void): () => void;
  onUpdateProgress(cb: (p: UpdateProgress) => void): () => void;
  desktopNotifications(): Promise<NotificationEntry[]>;
  desktopAnnouncements(): Promise<import('./generated/desktop').AnnouncementFeed | null>;
  desktopWfmStatus(): Promise<DesktopWfmStatus>;
  desktopWfmLogout(): Promise<void>;
  listenForTauriEvent<T>(event: string, cb: (payload: T) => void): () => void;
  desktopAddWatch(watch: NewWatch): Promise<Watch[]>;
  desktopCheckWatchesNow(): Promise<WatchOutcome[]>;
  desktopDeleteWatch(id: number): Promise<Watch[]>;
  desktopListWatches(): Promise<Watch[]>;
  desktopEelogStatus(): Promise<EeLogStatus>;
  /** Newest first; every stored trade without a limit. */
  desktopListTrades(limit?: number): Promise<TradeRow[]>;
  /** The Ledger's figures over every stored trade; `bounds` are local weeks (`weekBounds`),
   *  `sets` the ones the page reads its history with (`ledgerSets`). */
  desktopLedgerSummary(bounds: number[], sets: LedgerSet[]): Promise<LedgerSummary>;
  desktopOrderVerdicts(): Promise<import('./generated/desktop').OrderVerdicts>;
  /** Null goes back to the trade as the game logged it. */
  desktopSetTradeReading(id: number, reading: TradeReading | null): Promise<void>;
  desktopListingOutcomes(): Promise<ListingOutcomes>;
  desktopSetListingOutcomes(enabled: boolean): Promise<void>;
  /** Whether a detected sale may adjust the matching WFM listings. */
  desktopSetAutoClose(enabled: boolean): Promise<void>;
  currentOverlayResult(): Promise<import('./data').RelicOverlayResult | null>;
  currentGameNotice(): Promise<import('./desktop').GameNotice | null>;
  desktopLatestWatchOffer(): Promise<import('./desktop').WatchOffer | null>;
  desktopDismissWatchOffer(): Promise<void>;
  desktopCopyWatchWhisper(): Promise<void>;
  desktopRecheckWatchOffer(): Promise<import('./desktop').WatchOffer | null>;
  desktopNotificationPreferences(): Promise<NotificationPreferences>;
  desktopSaveNotificationPreferences(preferences: NotificationPreferences): Promise<NotificationPreferences>;
  desktopTestNotification(): Promise<string>;
  desktopWfmLogin(platform: string): Promise<void>;
  desktopWfmLoginCancel(): Promise<void>;
  desktopWfmLoginWithToken(token: string, platform: string): Promise<void>;
  desktopWfmUnlock(): Promise<void>;
  desktopReadNotifications(id?: number | null): Promise<void>;
  desktopClearNotifications(): Promise<void>;
  /** `requestId` tags this call's progress events; omit it when no counter is shown. */
  desktopLiveTopPrices(queries: LiveTopQuery[], requestId?: number): Promise<LiveTop[]>;
  isDesktopRuntime(): boolean;
  desktopRivenComps(weapon: string, stats?: RivenStatFilter | null): Promise<RivenAuction[]>;
  desktopPriceSharing(): Promise<import('./price-reports').PriceReportPreferences>;
  desktopRollVotes(): Promise<import('./price-reports').RollVote[]>;
  desktopSendRollVote(vote: import('./price-reports').RollVote): Promise<import('./price-reports').RollVote[]>;
  desktopCommunityRivenPrices(): Promise<import('./price-reports').CommunityRivenPrice[]>;
  desktopTradeSessionState(): Promise<import('./data').TradeSessionState>;
  encryptSnapshot(payloadJson: string, passphrase: string): Promise<EncryptedBlob>;
  decryptSnapshot(blobJson: string, passphrase: string): Promise<string>;
}
