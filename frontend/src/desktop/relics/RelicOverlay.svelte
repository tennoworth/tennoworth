<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { useDesktopServices } from '../shell/desktop-context';
  const { listenForTauriEvent, currentOverlayResult } = useDesktopServices();
  import { onMount } from 'svelte';
  
  
  import type { RelicOverlayResult } from '../../contracts/data';
  import { RELIC_OVERLAY_HIDE_EVENT, RELIC_OVERLAY_UPDATE_EVENT, RELIC_RECOMMENDATION_CONFIDENCE } from '../../contracts/events';

  let result = $state<RelicOverlayResult | null>(null);

  onMount(() => {
    let updated = false;
    let disposed = false;
    const update = (next: RelicOverlayResult | null) => { updated = true; result = next; };
    const hide = () => update(null);
    window.__TENNOWORTH_RELIC_OVERLAY_UPDATE__ = update;
    window.__TENNOWORTH_RELIC_OVERLAY_HIDE__ = hide;
    currentOverlayResult()
      .then((current) => { if (!disposed && !updated && current) result = current; })
      .catch(() => {});
    const unlistenUpdate = listenForTauriEvent<RelicOverlayResult>(RELIC_OVERLAY_UPDATE_EVENT, (payload) => {
      update(payload);
    });
    const unlistenHide = listenForTauriEvent(RELIC_OVERLAY_HIDE_EVENT, () => {
      hide();
    });
    return () => {
      disposed = true;
      unlistenUpdate();
      unlistenHide();
      delete window.__TENNOWORTH_RELIC_OVERLAY_UPDATE__;
      delete window.__TENNOWORTH_RELIC_OVERLAY_HIDE__;
    };
  });

  const price = (slot: RelicOverlayResult['slots'][number]) =>
    slot.livePlatinum ?? slot.cachedPlatinum;
</script>

<svelte:head><title>{t('overlay.title')}</title></svelte:head>

<div class="overlay" aria-live="polite">
  {#if result}
    {#each result.slots as slot (slot.index)}
      <article
        class="reward"
        class:best={slot.bestPlatinum && slot.confidence >= RELIC_RECOMMENDATION_CONFIDENCE}
        class:uncertain={slot.confidence < RELIC_RECOMMENDATION_CONFIDENCE}
        style:left={`${slot.box.x * 100}%`}
        style:top={`${slot.box.y * 100}%`}
        style:width={`${slot.box.width * 100}%`}
        style:--reward-scale={result.scale}
      >
        <div class="inner" style:transform={`scale(${result.scale})`}>
          {#if slot.bestPlatinum}<span class="best-flag">{t('overlay.bestPlat')}</span>{/if}
          {#if slot.bestDucats && !slot.bestPlatinum}<span class="ducat-flag">{t('overlay.bestDucats')}</span>{/if}
          <strong class="name">{slot.name ?? slot.rawText}</strong>
          <div class="facts">
            <b class="plat">{price(slot) == null ? '-' : `${price(slot)}p`}</b>
            <span>{slot.ducats == null ? '-d' : `${slot.ducats}d`}</span>
            <span>{slot.owned == null ? t('overlay.ownUnknown') : t('overlay.own', { count: slot.owned })}</span>
            <span class="source" class:cached={slot.livePlatinum == null}>{t(slot.livePlatinum == null ? 'overlay.cached' : 'overlay.live')}</span>
          </div>
          {#if slot.confidence < RELIC_RECOMMENDATION_CONFIDENCE}
            <span class="confidence">{t('overlay.check', { pct: Math.round(slot.confidence * 100) })}</span>
          {/if}
        </div>
      </article>
    {/each}
  {/if}
</div>

<style>
  :global(html.relic-overlay-surface), :global(html.relic-overlay-surface body), :global(html.relic-overlay-surface #app) { width: 100%; height: 100%; margin: 0; background: transparent !important; overflow: hidden; }
  .overlay { position: fixed; inset: 0; pointer-events: none; font-family: var(--font-body); color: var(--reward-fg); }
  .reward { position: absolute; box-sizing: border-box; padding: 0 var(--s2); transform: translateY(var(--s2)); }
  .inner { position: relative; width: calc(100% / var(--reward-scale, 1)); max-width: 15.625rem; min-height: 4rem; margin: auto; padding: var(--s2) var(--s3); border: 1px solid var(--reward-border); border-radius: var(--radius-panel); background: var(--reward-surface); transform-origin: top center; }
  /* A read the app is not sure of is a caution even on the best pick; the
     Wayland card follows the same order (tests/fixtures/reward-card-edge.json). */
  .reward.best .inner { border-color: var(--reward-good); }
  .reward.uncertain .inner { border-color: var(--reward-warning); border-style: dashed; }
  .best-flag, .ducat-flag { display: inline-block; margin-bottom: var(--s1); padding: 0 var(--s1); background: var(--reward-good); color: var(--reward-on-flag); font: 600 var(--text-caption)/var(--leading-body) var(--font-ui); letter-spacing: .08em; }
  .ducat-flag { background: var(--reward-fg); }
  .name { display: block; white-space: normal; overflow-wrap: anywhere; font-size: var(--text-caption); }
  .facts { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s1) var(--s2); color: var(--reward-muted); font: var(--text-caption)/var(--leading-body) var(--font-mono); }
  .plat { color: var(--reward-fg); font-size: var(--text-metric-lg); }
  .source { color: var(--reward-good); margin-left: auto; }
  /* A cached price is older than a live one: the overlay's caution hue. */
  .source.cached { color: var(--reward-warning); }
  .confidence { display: block; color: var(--reward-warning); font: var(--text-caption)/var(--leading-control) var(--font-mono); }
</style>
