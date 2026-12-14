<script lang="ts">
  // Without a name the picture is decorative: the item name sits beside it.
  // With one, the picture is a button that opens the item in the picture
  // viewer; the name beside it keeps its own link to warframe.market.
  // A missing or failed picture keeps the slot, so names stay aligned.
  // Not loading="lazy": WebKitGTK never starts a lazy image inside the app's
  // scrolling main pane, so every row past the first screen stayed blank.
  // Lists page at 100 rows at most.
  import { t } from '../i18n/i18n.svelte';
  import { itemArtUrl } from './item-art';
  import { showItemArt } from './item-art-viewer.svelte';

  let { slug, name }: { slug: string; name?: string } = $props();
  let src = $state<string | null>(null);
  let failed = $state(false);

  $effect(() => {
    const current = slug;
    let live = true;
    failed = false;
    void itemArtUrl(current).then((url) => {
      if (live) src = url;
    });
    return () => {
      live = false;
    };
  });
</script>

{#if name && src && !failed}
  <button
    type="button"
    class="item-art"
    aria-haspopup="dialog"
    aria-label={t('art.show', { item: name })}
    title={t('art.show', { item: name })}
    onclick={(event) => showItemArt({ slug, name, opener: event.currentTarget })}
  ><img {src} alt="" decoding="async" onerror={() => (failed = true)} /></button>
{:else}
  <span class="item-art" aria-hidden="true">
    {#if src && !failed}<img {src} alt="" decoding="async" onerror={() => (failed = true)} />{/if}
  </span>
{/if}
