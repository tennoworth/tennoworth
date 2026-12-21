<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { busy as waiting } from '../../ui/keyboard-actions';
  import { useDesktopServices } from '../shell/desktop-context';
  import { WATCH_FIRED_EVENT } from '../../contracts/events';
  import { MAX_WATCHES, type Watch, type WatchOutcome } from '../../contracts/desktop';
  import { humanError } from '../../contracts/errors';
  import { ago } from '../../ui/format';

  let { active, oncount }: {
    active: boolean;
    /** How many watches there are, so the shell offers X only when it has work. */
    oncount: (count: number) => void;
  } = $props();
  const { desktopListWatches, desktopDeleteWatch, desktopCheckWatchesNow, listenForTauriEvent } = useDesktopServices();

  let watches = $state<Watch[] | null>(null);
  let loadError = $state<string | null>(null);
  /** The last check's or removal's result, in words. */
  let note = $state<string | null>(null);
  let checking = $state(false);
  /** The watch whose Remove was pressed once; a second A removes it. */
  let armed = $state<number | null>(null);
  let busy = $state<number | null>(null);
  let list = $state<HTMLElement>();
  let generation = 0;

  function take(next: Watch[]) {
    watches = next;
    loadError = null;
    oncount(next.length);
  }

  let retrying = $state(false);
  async function load() {
    const mine = ++generation;
    try {
      const next = await desktopListWatches();
      if (mine === generation) take(next);
    } catch (error) {
      if (mine === generation) loadError = humanError(error);
    }
  }
  async function retry() {
    retrying = true;
    try { await load(); } finally { retrying = false; }
  }

  onMount(() => {
    void load();
    return listenForTauriEvent<WatchOutcome>(WATCH_FIRED_EVENT, () => void load());
  });
  // Prices move while the section is out of sight; read them again on the way in.
  $effect(() => { if (active) untrack(() => void load()); });

  async function remove(watch: Watch, row: number) {
    armed = null;
    busy = watch.id;
    generation++;
    try {
      take(await desktopDeleteWatch(watch.id));
      note = t('watches.stopped', { item: watch.name });
      await tick();
      // The row is gone: the one that took its place keeps the cursor.
      const rows = list?.querySelectorAll<HTMLElement>('.gm-row') ?? [];
      rows[Math.min(row, rows.length - 1)]?.focus({ preventScroll: true });
    } catch (error) {
      note = humanError(error);
    } finally {
      busy = null;
    }
  }

  function press(watch: Watch, row: number) {
    if (armed === watch.id) void remove(watch, row);
    else armed = watch.id;
  }

  export async function secondary() {
    if (checking || !watches?.length) return;
    checking = true;
    try {
      const hits = (await desktopCheckWatchesNow()).filter((outcome) => outcome.satisfied).length;
      note = hits ? t('watches.satisfied', { count: hits }) : t('watches.noneSatisfied');
      await load();
    } catch (error) {
      note = humanError(error);
    } finally {
      checking = false;
    }
  }

  const age = (unixSecs: number | null) => (unixSecs == null ? null : ago(unixSecs * 1000, Date.now()));
  const hit = (w: Watch) => w.last_price != null && (w.side === 'sell' ? w.last_price <= w.threshold : w.last_price >= w.threshold);
  let checkedAt = $derived(watches?.reduce<number | null>((latest, w) => (w.last_checked_at != null && (latest == null || w.last_checked_at > latest) ? w.last_checked_at : latest), null) ?? null);
</script>

<section class="gm-section" aria-labelledby="gm-watches-title">
  <header class="gm-head">
    <h2 id="gm-watches-title">{t('gaming.watches')}</h2>
    {#if watches?.length}
      <p class="muted" role="status">{t('gaming.watchesCount', { count: watches.length, max: MAX_WATCHES })}{#if checkedAt != null}{' · '}{t('gaming.watchesChecked', { age: age(checkedAt) ?? '' })}{/if}</p>
      <button type="button" class="gm-action" disabled={checking} onclick={secondary}><kbd class="gm-key">X</kbd>{checking ? t('watches.checking') : t('watches.checkNow')}</button>
    {/if}
  </header>
  {#if note}<p class="gm-tip muted" role="status">{note}</p>{/if}
  {#if loadError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{t('watches.loadFailed', { error: loadError })}</p>
      <button type="button" class="gm-action" data-pad-default {@attach waiting(() => retrying)} onclick={retry}>{retrying ? t('ui.retrying') : t('ui.retry')}</button>
    </div>
  {:else if watches === null}
    <div class="gm-empty"><p>{t('gaming.loadingWatches')}</p></div>
  {:else if !watches.length}
    <div class="gm-empty"><p>{t('gaming.noWatches')}</p></div>
  {:else}
    <ul class="gm-list" data-pad-scroll bind:this={list}>
      {#each watches as w, row (w.id)}
        <li>
          <button type="button" class={['gm-row', { hit: hit(w) }]} data-pad-default={row === 0 ? '' : undefined}
            data-item-slug={w.slug} data-item-name={w.name} disabled={busy === w.id}
            aria-label={armed === w.id ? t('watches.confirmRemove', { item: w.name }) : t('watches.removeItem', { item: w.subtype ? `${w.name} · ${w.subtype}` : w.name })}
            onclick={() => press(w, row)} onblur={() => { if (armed === w.id) armed = null; }}>
            <span class="gm-main">
              <span class="gm-name">{w.name}{#if w.subtype}<span class="gm-sub"> · {w.subtype}</span>{/if}</span>
              <span class="gm-sub">{t(w.side === 'sell' ? 'gaming.watchAsk' : 'gaming.watchBid', { price: w.threshold })}{#if hit(w)}{' · '}{t('watches.status.satisfied')}{/if}</span>
            </span>
            <span class="gm-figs">
              <span class="gm-big mono">{w.last_price ?? '-'}<span class="unit">p</span></span>
              <span class="gm-sub">{w.last_fired_at != null ? t('gaming.watchHit', { age: age(w.last_fired_at) ?? '' }) : t('gaming.watchNoHit')}</span>
            </span>
            <span class="gm-verb">{armed === w.id ? t('orders.confirm') : t('watches.remove')}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
  <p class="gm-tip muted">{t('gaming.watchesTip')}</p>
</section>
