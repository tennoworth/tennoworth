// The latest price-watch hit as both layouts show it: the offer while it is
// fresh, one recheck of warframe.market once the player is looking at the app,
// and Copy through the native clipboard. Rust owns the offer and its
// 15-minute life; this only follows it.
import { WATCH_OFFER_FRESH_SECS, type WatchOffer } from '../../contracts/desktop';
import { WATCH_OFFER_EVENT } from '../../contracts/events';
import { humanError } from '../../contracts/errors';
import { t } from '../../i18n/i18n.svelte';
import type { DesktopServices } from '../../contracts/services';

type OfferServices = Pick<DesktopServices, 'desktopLatestWatchOffer' | 'desktopDismissWatchOffer' | 'desktopCopyWatchWhisper' | 'desktopRecheckWatchOffer' | 'listenForTauriEvent'>;

const key = (o: WatchOffer) => `${o.watch_id}:${o.seen_at}`;

export class WatchOfferState {
  offer = $state<WatchOffer | null>(null);
  now = $state(Date.now());
  checking = $state(false);
  recheckError = $state('');
  copied = $state(false);
  copyError = $state('');
  // Offers already asked about; the recheck is once per offer.
  #asked = new Set<string>();
  #services: OfferServices;

  fresh = $derived(this.offer && this.now / 1000 - this.offer.seen_at < WATCH_OFFER_FRESH_SECS ? this.offer : null);
  age = $derived.by(() => {
    if (!this.fresh) return '';
    const minutes = Math.floor((this.now / 1000 - this.fresh.seen_at) / 60);
    return minutes < 1 ? t('format.justNow') : t('format.minutesAgo', { n: minutes });
  });

  constructor(services: OfferServices) {
    this.#services = services;
  }

  async load() {
    try {
      const next = await this.#services.desktopLatestWatchOffer();
      if (!next || !this.offer || key(next) !== key(this.offer)) { this.copied = false; this.copyError = ''; this.recheckError = ''; }
      this.offer = next;
      this.maybeRecheck();
    } catch { /* The offer is optional; a failed read leaves it as it was. */ }
  }

  // Only when the player is looking at the app: a hit that arrives while they
  // are in game costs warframe.market nothing until they switch over.
  maybeRecheck() {
    const fresh = this.fresh;
    if (!fresh || fresh.rechecked_at != null || this.#asked.has(key(fresh))) return;
    if (document.visibilityState !== 'visible' || !document.hasFocus()) return;
    this.#asked.add(key(fresh));
    this.checking = true; this.recheckError = '';
    this.#services.desktopRecheckWatchOffer()
      .then((next) => { if (next && this.offer && key(next) === key(this.offer)) this.offer = next; })
      .catch((e) => { this.recheckError = humanError(e); })
      .finally(() => { this.checking = false; });
  }

  async copy() {
    this.copyError = '';
    try { await this.#services.desktopCopyWatchWhisper(); this.copied = true; }
    catch (e) { this.copied = false; this.copyError = humanError(e); }
  }

  async dismiss() {
    this.offer = null;
    try { await this.#services.desktopDismissWatchOffer(); } catch { /* Rust drops it at expiry regardless. */ }
  }

  /** Follow the offer while mounted; returns the stop function. */
  start(): () => void {
    void this.load();
    const unlisten = this.#services.listenForTauriEvent(WATCH_OFFER_EVENT, () => void this.load());
    const tick = setInterval(() => { this.now = Date.now(); }, 30_000);
    const focus = () => { this.now = Date.now(); this.maybeRecheck(); };
    window.addEventListener('focus', focus);
    document.addEventListener('visibilitychange', focus);
    return () => {
      unlisten();
      clearInterval(tick);
      window.removeEventListener('focus', focus);
      document.removeEventListener('visibilitychange', focus);
    };
  }
}
