<script lang="ts">
  // The picture viewer: one item's picture, large and in its own colours, with
  // its name ready to copy into trade chat. Opened from a list picture; the
  // desktop shell mounts the one instance.
  import { t } from '../i18n/i18n.svelte';
  import { copyText } from './clipboard';
  import { wfmItemUrl } from './format';
  import { itemArtUrl } from './item-art';
  import { artViewer, type ViewedItem } from './item-art-viewer.svelte';

  let dialog: HTMLDialogElement;
  let shown = $state<ViewedItem | null>(null);
  let src = $state<string | null>(null);
  let fallback = $state<string | null>(null);
  let small = $state(false);
  let copy = $state<'idle' | 'copied' | 'failed'>('idle');
  let timer: ReturnType<typeof setTimeout> | undefined;

  $effect(() => {
    const item = artViewer.item;
    if (!item) return;
    let live = true;
    shown = item;
    copy = 'idle';
    src = null;
    fallback = null;
    small = false;
    void Promise.all([itemArtUrl(item.slug, 'large'), itemArtUrl(item.slug)]).then(([large, smallUrl]) => {
      if (!live) return;
      src = large ?? smallUrl;
      fallback = large ? smallUrl : null;
      small = !large;
    });
    if (!dialog.open) dialog.showModal();
    return () => {
      live = false;
    };
  });

  function largeFailed(): void {
    src = fallback;
    fallback = null;
    small = true;
  }

  async function copyName(): Promise<void> {
    if (!shown) return;
    copy = (await copyText(shown.name)) ? 'copied' : 'failed';
    clearTimeout(timer);
    if (copy === 'copied') timer = setTimeout(() => (copy = 'idle'), 2000);
  }

  function closed(): void {
    clearTimeout(timer);
    const opener = shown?.opener;
    artViewer.item = null;
    if (opener?.isConnected) opener.focus();
  }

  function containFocus(event: KeyboardEvent): void {
    if (event.key !== 'Tab') return;
    const controls = [...dialog.querySelectorAll<HTMLElement>('button:not(:disabled), a[href], [tabindex="0"]')].filter((el) => el.getClientRects().length > 0);
    const first = controls[0], last = controls.at(-1);
    const outside = !controls.includes(document.activeElement as HTMLElement);
    if (outside || (event.shiftKey ? document.activeElement === first : document.activeElement === last)) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  }

  function backdropClose(event: MouseEvent): void {
    if (event.target === dialog) dialog.close();
  }
</script>

<dialog
  bind:this={dialog}
  class="cryptobox item-art-viewer"
  aria-label={shown?.name}
  onkeydown={containFocus}
  onclose={closed}
  onclick={backdropClose}
>
  {#if shown}
    <form method="dialog">
      <header>
        <h3>{t('art.title')}</h3>
        <button class="btn">{t('art.close')}</button>
      </header>
      <div class="stage">
        {#if src}
          <img {src} class:small alt={shown.name} onerror={largeFailed} />
        {/if}
      </div>
      <div class="copy-row">
        <span class="name" tabindex="0" role="textbox" aria-readonly="true" aria-label={t('art.nameLabel')}>{shown.name}</span>
        <button type="button" class="btn primary" onclick={copyName}>{copy === 'copied' ? t('ui.copied') : t('art.copyName')}</button>
      </div>
      <p class="status" role="status" aria-live="polite">{copy === 'copied' ? t('art.copiedNote') : copy === 'failed' ? t('art.copyFailed') : ''}</p>
      <a class="market" href={wfmItemUrl(shown.slug)} target="_blank" rel="noopener noreferrer">{t('art.market')}</a>
    </form>
  {/if}
</dialog>

<style>
  dialog.item-art-viewer { width: min(36rem, calc(100vw - 2 * var(--s4))); max-width: none; overflow: auto; white-space: normal; }
  /* Anchored on the dialog's class so these outrank the shared cryptobox
     rules, which stack a form header's title over its description. */
  .item-art-viewer header { flex-direction: row; align-items: center; justify-content: space-between; gap: var(--s3); text-align: left; }
  .item-art-viewer h3 { flex: 1; min-width: 0; overflow-wrap: anywhere; }
  .item-art-viewer header .btn { color: var(--rail-fg); background: transparent; border-color: var(--rail-muted); }
  /* The picture is the subject here, so it keeps its own colours rather than
     the list's ink duotone. Until the host has the large size, the list's
     64px picture stands in at twice its size rather than as a postage stamp. */
  .stage {
    display: grid; place-items: center;
    height: min(24rem, 50vh); min-height: 8rem;
    background: var(--panel-2); border: 1px solid var(--border);
  }
  .stage img { display: block; max-width: 100%; max-height: 100%; object-fit: contain; }
  .stage img.small { width: 8rem; height: 8rem; }
  .copy-row { display: flex; flex-wrap: wrap; align-items: stretch; gap: var(--s2); }
  .name {
    flex: 1 1 14rem; min-width: 0;
    display: flex; align-items: center;
    min-height: var(--ctl); padding: 0 var(--s3);
    border: 1px solid var(--border); background: var(--panel);
    font: 600 var(--text-section)/var(--leading-body) var(--font-body);
    color: var(--fg); overflow-wrap: anywhere;
    user-select: all; cursor: text;
  }
  .name:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .status { margin: 0; min-height: 1lh; font-size: var(--text-caption); color: var(--muted); }
  .market { align-self: flex-start; font-size: var(--text-control); }
</style>
