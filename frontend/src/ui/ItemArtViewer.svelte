<script lang="ts">
  // The picture viewer: one item's picture, large and in its own colours, with
  // its name and game text ready to copy into trade chat. Opened from a list
  // picture; the desktop shell mounts the one instance.
  import type { ItemText } from '../contracts/desktop';
  import { t } from '../i18n/i18n.svelte';
  import { copyText } from './clipboard';
  import { wfmItemUrl } from './format';
  import { itemArtUrl } from './item-art';
  import { artViewer, type ViewedItem } from './item-art-viewer.svelte';

  // The desktop passes a native copy: WebKit refuses its own clipboard API when a
  // controller press, not a click, started the copy.
  let { loadText, copy: copyNative }: { loadText?: (slug: string) => Promise<ItemText | null>; copy?: (text: string) => Promise<void> } = $props();

  type Copied = 'idle' | 'name' | 'text' | 'both' | 'failed';

  let dialog: HTMLDialogElement;
  let shown = $state<ViewedItem | null>(null);
  let src = $state<string | null>(null);
  let fallback = $state<string | null>(null);
  let small = $state(false);
  let text = $state<ItemText | null>(null);
  let textState = $state<'loading' | 'ready'>('ready');
  let copied = $state<Copied>('idle');
  let timer: ReturnType<typeof setTimeout> | undefined;

  /** The game text as display lines: the max-rank effect, then a description that adds to it. */
  const lines = $derived.by(() => {
    if (!text) return [] as string[];
    const stats = text.stats.filter(Boolean);
    const description = text.description?.trim();
    return description && !stats.some((line) => line.includes(description)) ? [...stats, description] : stats;
  });

  /** Every rank's effect, for the table; a single rank says no more than the max-rank lines. */
  const ranks = $derived(text && text.ranks.length > 1 ? text.ranks : []);
  /** The description when the rank table already shows the effect lines. */
  const description = $derived.by(() => {
    const value = text?.description?.trim();
    return value && !text?.stats.some((line) => line.includes(value)) ? value : null;
  });
  /** A mod's cost at rank r is its drain plus r; a negative drain (auras, stances) adds that much capacity instead. */
  const cost = (rank: number): string | null => {
    const drain = text?.drain;
    if (drain == null) return null;
    return drain < 0 ? `+${-drain + rank}` : String(drain + rank);
  };

  // Trade chat takes one line, so copied text is joined into one.
  const oneLine = (parts: string[]): string => parts.join(' ').replace(/\s+/g, ' ').trim();

  $effect(() => {
    const item = artViewer.item;
    if (!item) return;
    let live = true;
    shown = item;
    copied = 'idle';
    src = null;
    fallback = null;
    small = false;
    text = null;
    textState = loadText ? 'loading' : 'ready';
    void Promise.all([itemArtUrl(item.slug, 'large'), itemArtUrl(item.slug)]).then(([large, smallUrl]) => {
      if (!live) return;
      src = large ?? smallUrl;
      fallback = large ? smallUrl : null;
      small = !large;
    });
    if (loadText) {
      void loadText(item.slug)
        .catch(() => null)
        .then((found) => {
          if (!live) return;
          text = found;
          textState = 'ready';
        });
    }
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

  async function copy(kind: Exclude<Copied, 'idle' | 'failed'>): Promise<void> {
    if (!shown) return;
    const value = kind === 'name' ? shown.name : kind === 'text' ? oneLine(lines) : oneLine([`${shown.name}:`, ...lines]);
    const ok = copyNative ? await copyNative(value).then(() => true, () => false) : await copyText(value);
    copied = ok ? kind : 'failed';
    clearTimeout(timer);
    if (copied !== 'failed') timer = setTimeout(() => (copied = 'idle'), 2500);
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
      <div class="layout">
        <div class="stage">
          {#if src}<img {src} class={{ small }} alt={shown.name} onerror={largeFailed} />{/if}
        </div>
        <div class="facts">
          <span class="name" tabindex="0" role="textbox" aria-readonly="true" aria-label={t('art.nameLabel')}>{shown.name}</span>
          <section class="text" aria-label={t('art.textLabel')} aria-busy={textState === 'loading'}>
            {#if textState === 'loading'}
              <p class="muted">{t('art.textLoading')}</p>
            {:else if ranks.length}
              {#if description}
                <div class="lines" tabindex="0" role="textbox" aria-readonly="true" aria-multiline="true" aria-label={t('art.textLabel')}>
                  <p>{description}</p>
                </div>
              {/if}
              <table class="tw ranks">
                <caption class="kicker">{t('art.byRank')}</caption>
                <thead>
                  <tr>
                    <th scope="col">{t('art.rank')}</th>
                    <th scope="col" class="l">{t('art.effect')}</th>
                    {#if cost(0) !== null}<th scope="col">{(text?.drain ?? 0) < 0 ? t('art.capacity') : t('art.cost')}</th>{/if}
                  </tr>
                </thead>
                <tbody>
                  {#each ranks as effect, rank (rank)}
                    <tr class={{ top: rank === ranks.length - 1 }}>
                      <th scope="row">{rank}</th>
                      <td class="l">{#each effect as line, i (i)}<span>{line}</span>{/each}</td>
                      {#if cost(rank) !== null}<td>{cost(rank)}</td>{/if}
                    </tr>
                  {/each}
                </tbody>
              </table>
            {:else if lines.length}
              {#if text?.stats.length}<p class="kicker">{t('art.maxRank')}</p>{/if}
              <div class="lines" tabindex="0" role="textbox" aria-readonly="true" aria-multiline="true" aria-label={t('art.textLabel')}>
                {#each lines as line, i (i)}<p>{line}</p>{/each}
              </div>
            {:else}
              <p class="muted">{t('art.noText')}</p>
            {/if}
          </section>
          <div class="actions">
            <button type="button" class="btn primary" data-pad-default onclick={() => copy('name')}>{copied === 'name' ? t('ui.copied') : t('art.copyName')}</button>
            <button type="button" class="btn" disabled={!lines.length} onclick={() => copy('text')}>{copied === 'text' ? t('ui.copied') : t('art.copyText')}</button>
            <button type="button" class="btn" disabled={!lines.length} onclick={() => copy('both')}>{copied === 'both' ? t('ui.copied') : t('art.copyBoth')}</button>
          </div>
          <p class="status" role="status" aria-live="polite">{copied === 'name' ? t('art.copiedNote') : copied === 'text' ? t('art.copiedText') : copied === 'both' ? t('art.copiedBoth') : copied === 'failed' ? t('art.copyFailed') : ''}</p>
          <a class="market" href={wfmItemUrl(shown.slug)} target="_blank" rel="noopener noreferrer">{t('art.market')}</a>
        </div>
      </div>
    </form>
  {/if}
</dialog>

<style>
  dialog.item-art-viewer { width: min(60rem, calc(100vw - 2 * var(--s4))); max-width: none; overflow: auto; white-space: normal; }
  /* Anchored on the dialog's class so these outrank the shared cryptobox
     rules, which stack a form header's title over its description. */
  .item-art-viewer header { flex-direction: row; align-items: center; justify-content: space-between; gap: var(--s3); text-align: left; }
  .item-art-viewer h3 { flex: 1; min-width: 0; }
  .item-art-viewer header .btn { color: var(--rail-fg); background: transparent; border-color: var(--rail-muted); }
  /* Side by side when there is room: a mod card is tall, its text is short. */
  .layout { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--s4); }
  @media (min-width: 52rem) {
    .layout { grid-template-columns: minmax(0, 1.1fr) minmax(0, 1fr); align-items: start; }
  }
  /* The picture is the subject here, so it keeps its own colours rather than
     the list's ink duotone. Until the host has the large size, the list's
     64px picture stands in at twice its size rather than as a postage stamp. */
  .stage {
    display: grid; place-items: center;
    height: min(34rem, 62vh); min-height: 10rem;
    background: var(--panel-2); border: 1px solid var(--border);
    padding: var(--s3);
  }
  .stage img { display: block; max-width: 100%; max-height: 100%; object-fit: contain; }
  .stage img.small { width: 8rem; height: 8rem; }
  .facts { display: flex; flex-direction: column; gap: var(--s3); min-width: 0; }
  .name, .lines { border: 1px solid var(--border); background: var(--panel); color: var(--fg); cursor: text; }
  .name {
    display: block; padding: var(--s2) var(--s3);
    font: 600 var(--text-section)/var(--leading-body) var(--font-body);
    overflow-wrap: anywhere; user-select: all;
  }
  .text { display: flex; flex-direction: column; gap: var(--s1); min-height: 4lh; }
  .kicker { margin: 0; font: 600 var(--text-caption)/var(--leading-body) var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .lines { padding: var(--s2) var(--s3); font: var(--text-body)/var(--leading-body) var(--font-body); user-select: text; }
  .lines p { margin: 0; }
  .lines p + p { margin-top: var(--s2); }
  /* Every rank at once, like the wiki's stats table; the max rank, which the
     copied text quotes, is the bold row. The dialog scrolls, so the header
     stays in the table rather than sticking to the dialog's edge. */
  .ranks { border: 1px solid var(--border); background: var(--panel); }
  .ranks caption { text-align: left; padding-bottom: var(--s1); }
  .ranks th { position: static; }
  .ranks tbody th { height: var(--row); padding: 0 var(--cell); border-top: 1px var(--rule) var(--hairline); background: none; font-family: var(--font-mono); font-size: var(--text-body); letter-spacing: normal; color: var(--muted); font-weight: 400; }
  .ranks td.l span { display: block; }
  .ranks tr.top :is(th, td) { color: var(--fg); font-weight: 600; }
  .muted { margin: 0; color: var(--muted); font-size: var(--text-control); }
  .name:focus-visible, .lines:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  .actions { display: flex; flex-wrap: wrap; gap: var(--s2); }
  .status { margin: 0; min-height: 1lh; font-size: var(--text-caption); color: var(--muted); }
  .market { align-self: flex-start; font-size: var(--text-control); }
</style>
