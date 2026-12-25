import { extractRivens, type OwnedRiven } from '../../domain/rivens';
import { type Catalogs } from '../../contracts/catalogs';
import { diffOwned, type SaveSnapshotInput } from '../../domain/snapshot';
import { replacesMarket } from '../../domain/market';
import { errorDetail, humanError, type DiagnosticDetail } from '../../contracts/errors';
import type { StateStore } from '../../contracts/state-store';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { Market, OwnedRecord, Inventory } from '../../contracts/data';
import { t } from '../../i18n/i18n.svelte';

type Phase = 'idle' | 'loading' | 'done' | 'error';

export class InventoryController {
  constructor(private store: StateStore, private transport: Pick<DesktopCapabilities, 'loadCachedMarket' | 'refreshMarket' | 'fetchInventory'>, private sources: { loadMarket(): Promise<Market>; loadCatalogs(): Promise<Catalogs>; normalizeInventory(data: Inventory, catalogs: Catalogs, market: Market): Promise<{ owned: Map<string, OwnedRecord>; unresolved: Record<string, number>; flatCount: number }> }) { }
  phase = $state<Phase>('idle');
  /** False until startup has looked for a saved scan. Until then "no
   *  inventory" is unknown, not empty: the shell must not offer first run. */
  restored = $state(false);
  refreshFailed = $state(false);
  noTradeables = $state(false);
  source = $state<'scan' | 'saved' | 'import' | null>(null);
  error = $state<string | null>(null);
  /** The typed category/status behind `error` (no message text). */
  errorFailure = $state<DiagnosticDetail | null>(null);
  marketLoadError = $state<string | null>(null);
  /** The typed category/status behind `marketLoadError`. */
  marketFailure = $state<DiagnosticDetail | null>(null);
  marketReloading = $state(false);
  inventoryName = $state<string | null>(null);
  nativeSnapshotId = $state<number | null>(null);
  lastUpdated = $state<number | null>(null);
  catalogs = $state<Catalogs | null>(null);
  // Raw: the snapshot is only ever replaced whole. Deep state proxied its
  // ~3 MB, which every planner call serialized through proxy traps.
  market = $state.raw<Market | null>(null);
  resolved = $state<{ owned: Map<string, OwnedRecord>; unresolved: Record<string, number> }>({
    owned: new Map(),
    unresolved: {},
  });
  ownedRivens = $state<OwnedRiven[]>([]);
  deltas = $state<Map<string, number>>(new Map());
  previousOwned = $state<Map<string, OwnedRecord> | null>(null);
  pullingInventory = $state(false);
  pullError = $state<string | null>(null);
  /** The typed category/status behind `pullError` (no message text). */
  pullFailure = $state<DiagnosticDetail | null>(null);

  private generation = 0;
  private persistence = Promise.resolve();
  /** The scan on screen as the game gave it, while this session has it: a
   *  row's key depends on the market (a fish's size is a row of its own only
   *  while the market prices it), so a new market keys the scan again. */
  private lastScan: Inventory | null = null;

  cancelPending(): void {
    this.generation += 1;
  }

  private persist(write: () => Promise<void>): Promise<void> {
    const pending = this.persistence.then(write);
    this.persistence = pending.catch(() => {});
    return pending;
  }

  private saveSnapshot(generation: number, input: SaveSnapshotInput, timestamp = Date.now()): Promise<void> {
    return this.persist(async () => {
      if (generation === this.generation) await this.store.saveSnapshot(input, timestamp);
    });
  }

  clear(): Promise<void> {
    this.cancelPending();
    this.refreshFailed = false;
    this.noTradeables = false;
    this.source = null;
    this.inventoryName = null;
    this.lastUpdated = null;
    this.nativeSnapshotId = null;
    this.resolved = { owned: new Map(), unresolved: {} };
    this.lastScan = null;
    this.ownedRivens = [];
    this.deltas = new Map();
    this.previousOwned = null;
    this.error = null;
    this.errorFailure = null;
    this.pullError = null;
    this.pullFailure = null;
    this.phase = 'idle';
    // A native write already dispatched cannot be cancelled. Clear must run
    // after it so a late completion cannot restore the forgotten snapshot.
    return this.persist(() => this.store.clearSnapshot());
  }

  /** Loads the snapshot for a first-run window that has no scan yet. A failure
   *  is kept, so the views built on prices offer the reload instead of
   *  waiting; the next load that lands clears it. */
  async preloadMarket(): Promise<void> {
    // A restore that already failed has said so in its own words.
    if (this.market || this.marketLoadError) return;
    try {
      this.adoptMarket(await this.loadBestMarket());
    } catch (e) {
      console.error(e);
      if (!this.market) {
        this.marketLoadError = t('inventory.pricesOfflineNoScan');
        this.marketFailure = errorDetail(e);
      }
    }
  }

  /** Show `loaded` unless the refresh, which starts with the app, has already
   *  brought newer prices. Returns the snapshot on screen. */
  private adoptMarket(loaded: Market): Market {
    if (!this.market || replacesMarket(this.market.updated_at, loaded.updated_at, Date.now())) this.market = loaded;
    return this.market;
  }

  async loadBestMarket(): Promise<Market> {
    const cached = await this.transport.loadCachedMarket();
    return cached ?? (await this.sources.loadMarket());
  }

  /** Loads the price snapshot again after it failed, the way startup loads
   *  it. The error stays until a snapshot lands, so its notice and button do
   *  not drop out while the reload runs; a press during one is ignored. */
  async reloadMarket(): Promise<void> {
    if (this.marketReloading) return;
    this.marketReloading = true;
    const generation = this.generation;
    try {
      const market = await this.loadBestMarket();
      if (generation !== this.generation) return;
      if (!this.market) this.market = market;
      this.marketLoadError = null;
      this.marketFailure = null;
      await this.rekeyScan(this.market);
    } catch (e) {
      console.error('market reload failed', e);
    } finally {
      this.marketReloading = false;
    }
  }

  async refreshMarketInBackground(): Promise<void> {
    try {
      const res = await this.transport.refreshMarket();
      if (!res.updated || !res.market) return;
      // Swap when we have nothing yet, the current stamp is unusable or
      // implausibly far ahead, or the fetched snapshot is strictly newer
      // (guards a server rollback serving an older snapshot than we show).
      if (replacesMarket(this.market?.updated_at, res.market.updated_at, Date.now())) {
        this.market = res.market;
        this.marketLoadError = null;
        this.marketFailure = null;
        await this.rekeyScan(res.market);
      }
    } catch (e) {
      console.error('market refresh failed', e);
    }
  }

  /** Key the scan on screen against `market`, as native keys it, so the
   *  rows still match native holdings after a market swap. */
  private async rekeyScan(market: Market): Promise<void> {
    const scan = this.lastScan;
    if (!scan || !this.catalogs) return;
    const generation = this.generation;
    const { owned, unresolved } = await this.sources.normalizeInventory(scan, this.catalogs, market);
    if (generation !== this.generation || this.market !== market || this.lastScan !== scan || owned.size === 0) return;
    const before = [...this.resolved.owned.keys()].sort().join('\n');
    if ([...owned.keys()].sort().join('\n') === before) return;
    this.resolved = { owned, unresolved };
  }

  async handleInventory({ name, data, snapshotId = null }: { name: string; data: Inventory; snapshotId?: number | null }) {
    const generation = ++this.generation;
    this.phase = 'loading';
    this.error = null;
    this.errorFailure = null;
    this.pullError = null;
    this.pullFailure = null;
    try {
      const [catalogs, loaded] = await Promise.all([
        this.catalogs ?? this.sources.loadCatalogs(),
        this.market ?? this.loadBestMarket().catch((e: unknown) => {
          // Kept even when a newer load superseded this one: with no market
          // and no error, the price-built views would wait with no reload.
          if (!this.market) {
            this.marketLoadError = t('inventory.pricesOffline');
            this.marketFailure = errorDetail(e);
          }
          throw e;
        }),
      ]);
      if (generation !== this.generation) return;
      this.catalogs = catalogs;
      const market = this.adoptMarket(loaded);
      this.marketLoadError = null;
      this.marketFailure = null;
      const { owned, unresolved, flatCount } = await this.sources.normalizeInventory(data, catalogs, market);
      if (generation !== this.generation) return;
      const rivens = extractRivens(data);
      if (owned.size === 0) {
        this.refreshFailed = false;
        this.noTradeables = true;
        this.pullError = flatCount === 0
          ? t('inventory.notFound')
          : t('inventory.nothingTradeable');
        this.pullFailure = { category: 'unclassified_error', httpStatus: null };
        this.phase = 'idle';
        return;
      }
      const previous = await this.store.loadSnapshot();
      if (generation !== this.generation) return;
      await this.saveSnapshot(generation, { invName: name, owned, rivens, nativeSnapshotId: snapshotId });
      if (generation !== this.generation) return;
      this.deltas = diffOwned(previous?.owned, owned);
      this.previousOwned = previous?.owned ?? null;
      this.nativeSnapshotId = snapshotId;
      this.inventoryName = name;
      this.resolved = { owned, unresolved };
      this.lastScan = data;
      this.ownedRivens = rivens;
      this.lastUpdated = Date.now();
      this.refreshFailed = false;
      this.noTradeables = false;
      this.source = 'scan';
      this.phase = 'done';
    } catch (e) {
      if (generation !== this.generation) return;
      console.error(e);
      this.error = humanError(e);
      this.errorFailure = errorDetail(e);
      this.refreshFailed = true; this.noTradeables = false;
      this.phase = 'error';
    }
  }

  async handleImported({ invName, ts, ownedMap, rivens }: { invName: string; ts: number; ownedMap: Map<string, OwnedRecord>; rivens: OwnedRiven[] }) {
    const generation = ++this.generation;
    this.phase = 'loading';
    this.error = null;
    this.errorFailure = null;
    this.pullError = null;
    this.pullFailure = null;
    try {
      const previous = await this.store.loadSnapshot();
      if (generation !== this.generation) return;
      const market = this.market ?? await this.loadBestMarket();
      if (generation !== this.generation) return;
      await this.saveSnapshot(generation, { invName, owned: ownedMap, rivens }, ts);
      if (generation !== this.generation) return;
      this.nativeSnapshotId = null;
      this.inventoryName = invName;
      this.lastUpdated = ts;
      this.refreshFailed = false;
      this.noTradeables = false;
      this.source = 'import';
      this.deltas = diffOwned(previous?.owned, ownedMap);
      this.previousOwned = previous?.owned ?? null;
      this.resolved = { owned: ownedMap, unresolved: {} };
      this.lastScan = null;
      // The backup's rivens replace the previous scan's, even when it has none:
      // they must not stay on screen beside the imported inventory.
      this.ownedRivens = rivens;
      this.adoptMarket(market);
      this.error = null;
      this.pullError = null;
      this.phase = 'done';
    } catch (error) {
      if (generation !== this.generation) return;
      this.error = humanError(error);
      this.errorFailure = errorDetail(error);
      this.refreshFailed = true; this.noTradeables = false;
      this.phase = 'error';
      throw error;
    }
  }

  async pullInventory() {
    if (this.pullingInventory) return;
    const generation = ++this.generation;
    this.pullingInventory = true;
    this.pullError = null;
    this.pullFailure = null;
    try {
      const { data, snapshotId } = await this.transport.fetchInventory();
      if (generation !== this.generation) return;
      await this.handleInventory({
        name: 'inventory (from game)',
        data, snapshotId,
      });
    } catch (e) {
      if (generation === this.generation) {
        this.pullError = humanError(e);
        this.pullFailure = errorDetail(e);
        this.refreshFailed = true;
        this.noTradeables = false;
      }
    } finally {
      this.pullingInventory = false;
    }
  }

  /**
   * Adopt a scan the app took on its own. The payload is already parsed and
   * validated, so nothing here may report "couldn't scan".
   */
  async adoptScan(data: Inventory, snapshotId: number | null): Promise<void> {
    await this.handleInventory({ name: 'inventory (from game)', data, snapshotId });
  }

  async restore() {
    try { await this.#restore(); } finally { this.restored = true; }
  }

  async #restore() {
    // Startup can reach this after a user acts while the health check awaits IPC.
    if (this.generation !== 0) return;
    const generation = ++this.generation;
    try {
      const snap = await this.store.loadSnapshot();
      if (generation !== this.generation) return;
      if (snap) {
        this.source = 'saved';
        this.inventoryName = snap.invName;
        this.lastUpdated = snap.ts;
        this.nativeSnapshotId = snap.nativeSnapshotId;
        this.resolved = { owned: snap.owned, unresolved: {} };
        this.ownedRivens = snap.rivens;
        if (!this.market) {
          try {
            const market = await this.loadBestMarket();
            if (generation !== this.generation) return;
            this.adoptMarket(market);
          } catch (e) {
            if (generation !== this.generation) return;
            // We already have the restored inventory in hand - a failed price
            // refresh must NOT throw us back to cold-start and hide the user's
            // data. Render from the snapshot; flag prices unavailable.
            console.error(e);
            this.marketLoadError = t('inventory.pricesOffline');
            this.marketFailure = errorDetail(e);
          }
        }
        // No explicit recompute: the results $effect tracks resolved/market and
        // flushes before paint.
        if (generation !== this.generation) return;
        this.phase = 'done';
      }
    } catch (e) {
      if (generation !== this.generation) return;
      console.error(e);
      this.error = humanError(e);
      this.errorFailure = errorDetail(e);
      this.refreshFailed = true; this.noTradeables = false;
      this.phase = 'error';
    }
  }
}
