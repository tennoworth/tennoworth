import { WFM_ACCESS_EVENT, type AccessStatus } from '../../contracts/generated/desktop';
import type { DesktopServices } from '../../contracts/services';
import { DesktopCmdError } from '../../contracts/errors';
import { type DesktopCapabilities, type DesktopWfmStatus } from '../../contracts/desktop';
import type { PendingPlan, ItemResult } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import type { SessionRequest } from '../../domain/trade-session';
import { humanError } from '../../contracts/errors';
type Port = Pick<DesktopCapabilities, 'resumePendingPlan' | 'discardPendingPlan' | 'getPendingPlan'> & { status(): Promise<DesktopWfmStatus>; logout(): Promise<void> };

export class ListingController {
  constructor(private port: Port, private requestAuth: (code: string, next?: string) => void) { }
  ordersSummary = $state<{ live: number; issues: number } | null>(null);
  wfmStatus = $state<{ logged_in: boolean; unlocked: boolean } | null>(null);
  pendingPlan = $state<PendingPlan | null>(null);
  resumePhase = $state<'idle' | 'running' | 'done' | 'error'>('idle');
  resumeError = $state<string | null>(null);
  resumeResults = $state<ItemResult[]>([]);
  /** The last resume left an unconfirmed listing it could not settle. */
  resumeUnresolved = $state(false);
  durabilityError = $state<string | null>(null);
  sessionEpoch = $state(0);
  listingOpen = $state(false);
  reviewRowsOverride = $state<ListingCandidate[] | null>(null);
  /** The request a Trade Session batch under review was planned from. */
  reviewSessionRequest = $state<SessionRequest | null>(null);
  /** A send is in flight, so the saved plan is not yet a settled record. */
  submitting = $state(false);
  /** A pending read was asked for while a send was in flight. */
  private refreshAfterSend = false;
  /** Re-read the saved batch.
   *
   * While a send is in flight the saved file is a snapshot of *work in
   * progress*, not a record of unfinished work: the native side writes it
   * before the first request and deletes it once the batch completes. Reading
   * it mid-send therefore captures an all-pending plan that is about to stop
   * existing, and nothing re-reads it afterwards - so a close during a send
   * would leave a phantom "interrupted batch" that Resume cannot act on. A
   * request made during a send is held and replayed once the send settles.
   */
  async refreshPendingPlan(): Promise<boolean> {
    if (this.submitting) {
      this.refreshAfterSend = true;
      return false;
    }
    try {
      this.pendingPlan = await this.port.getPendingPlan();
      if (this.resumePhase === 'error') {
        this.resumePhase = 'idle';
        this.resumeError = null;
      }
      return true;
    } catch (error) {
      this.resumeError = humanError(error);
      this.resumePhase = 'error';
      return false;
    }
  }

  /** Mark a send in flight, and on release read the settled plan. */
  async trackSend<T>(send: () => Promise<T>): Promise<T> {
    this.submitting = true;
    try {
      return await send();
    } finally {
      this.submitting = false;
      if (this.refreshAfterSend) {
        this.refreshAfterSend = false;
        await this.refreshPendingPlan();
      }
    }
  }

  async doResume() {
    if (this.resumePhase === 'running') return;
    this.resumePhase = 'running';
    this.resumeError = null;
    this.resumeUnresolved = false;
    try {
      const resp = await this.port.resumePendingPlan();
      this.resumeResults = resp?.results ?? [];
      this.durabilityError = resp?.durability_error ?? null;
      // The account's orders changed under views that only reload on this.
      if (this.resumeResults.some(r => r.status === 'ok')) this.sessionEpoch += 1;
      if (!await this.refreshPendingPlan()) return;
      this.resumePhase = this.pendingPlan ? 'idle' : 'done';
      // A resume that settles nothing leaves the banner as it was; without
      // this it reads as though the button did nothing.
      this.resumeUnresolved = !!this.pendingPlan && this.resumeResults.some(r => r.status === 'uncertain_mutation');
    } catch (e) {
      // Desktop locked-session rejection: keep the banner (the plan is still
      // pending) and open the matching auth dialog - Resume works after that.
      if (e instanceof DesktopCmdError && (e.code === 'needs_login' || e.code === 'needs_unlock')) {
        this.resumePhase = 'idle';
        this.requestAuth(e.code);
        return;
      }
      this.resumePhase = 'error';
      this.resumeError = humanError(e);
    }
  }
  async doDiscard() {
    try { await this.port.discardPendingPlan(); } catch (error) { this.resumeError = humanError(error); this.resumePhase = 'error'; return; }
    this.pendingPlan = null;
    this.resumePhase = 'idle';
    this.resumeResults = [];
    this.resumeUnresolved = false;
    this.durabilityError = null;
  }
  handleWfmUnlocked(next: string | null) {
    this.sessionEpoch += 1;
    if (next === 'list') this.listingOpen = true;
  }
  async handleWfmLogout() {
    const previousStatus = this.wfmStatus;
    try {
      await this.port.logout();
    } catch (error) {
      this.wfmStatus = await this.port.status().catch(() => previousStatus);
      // Bring up the saved-batch banner, where the batch can be resumed or discarded.
      if (error instanceof DesktopCmdError && error.code === 'pending_plan') await this.refreshPendingPlan();
      throw error;
    }
    this.wfmStatus = { logged_in: false, unlocked: false };
    this.ordersSummary = null;
    this.listingOpen = false;
    this.sessionEpoch += 1;
  }
  async openListingFlow(overrideRow: ListingCandidate | ListingCandidate[] | null = null, sessionRequest: SessionRequest | null = null) {
    this.reviewRowsOverride = Array.isArray(overrideRow) ? overrideRow : overrideRow ? [overrideRow] : null;
    this.reviewSessionRequest = sessionRequest;
    try {
      const s = await this.port.status();
      if (s.unlocked) this.listingOpen = true;
      else this.requestAuth(s.logged_in ? 'needs_unlock' : 'needs_login', 'list');
    } catch (e) {
      // Status probe failed (IPC fault) - open the modal anyway; Send will
      // surface the typed code and route to the right dialog.
      console.error('wfm auth status check failed', e);
      this.listingOpen = true;
    }
  }
}

export class WfmAccessController {
  constructor(private port: Pick<DesktopServices, 'desktopAccessStatus' | 'listenForTauriEvent'>) {}
  status = $state<AccessStatus | null>(null);
  now = $state(Date.now());
  cooling = $derived(!!this.status && this.status.cooldown_until_ms > this.now);
  mutationsBlocked = $derived(this.cooling || !!this.status?.mutations_paused);
  message = $derived.by(() => {
    const status = this.status;
    if (!status) return null;
    if (this.cooling) {
      const deadline = new Date(status.cooldown_until_ms);
      return `Market access is cooling down${Number.isFinite(deadline.getTime()) ? ` until ${deadline.toLocaleString()}` : ''}. Unfinished listings stay saved and require Resume.`;
    }
    const rules = status.restrictions;
    const paused = [rules.pause_all ? 'all market access' : null, rules.pause_background ? 'background checks' : null, rules.pause_contracts ? 'contract searches' : null, rules.pause_mutations ? 'listing changes' : null, rules.pause_websockets ? 'live watch updates' : null].filter(Boolean);
    const reason = status.reason.trim();
    if (paused.length) return `Paused: ${paused.join(', ')}.${reason ? ` ${reason}${/[.!?]$/.test(reason) ? '' : '.'}` : ''} Cached inventory and prices remain available.`;
    if (status.queue_count > 0) return `Waiting for market access · ${status.queue_count} queued. Your edits are preserved.`;
    return null;
  });
  start() {
    let live = true;
    let receivedEvent = false;
    // `now` only has to move when a cooldown ends, so one timer per cooldown
    // replaces a once-a-second tick that ran for the whole session.
    let timer: ReturnType<typeof setTimeout> | undefined;
    const sync = () => {
      clearTimeout(timer);
      timer = undefined;
      this.now = Date.now();
      const until = this.status?.cooldown_until_ms ?? 0;
      if (live && until > this.now) timer = setTimeout(sync, Math.min(until - this.now, 2 ** 31 - 1));
    };
    const stop = this.port.listenForTauriEvent<AccessStatus>(WFM_ACCESS_EVENT, status => { receivedEvent = true; this.status = status; sync(); });
    void this.port.desktopAccessStatus().then(status => { if (live && !receivedEvent) { this.status = status; sync(); } }).catch(() => {});
    return () => { live = false; stop(); clearTimeout(timer); };
  }
}
