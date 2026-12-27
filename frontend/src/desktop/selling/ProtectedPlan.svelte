<script lang="ts">
  import { untrack } from 'svelte';
  import { busy, focusLater } from '../../ui/keyboard-actions';
  import type { Market, OwnedRecord } from '../../contracts/data';
  import { keepable, type ProtectionController } from './protection.svelte';
  import Select from '../../ui/Select.svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { MAX_PROTECTED } from '../../domain/limits';
  import { tierText } from '../../ui/format';
  let { controller, owned, market, onconnect, account = null, reserveCopies, keepError, onsetKeep, unavailableCount, unavailable, onscan, scanning = false }: { controller: ProtectionController; owned: Map<string, OwnedRecord>; market: Market | null; onconnect(): void; account?: 'signed-out' | 'locked' | null; reserveCopies: number; keepError: string | null; onsetKeep(input: HTMLInputElement): Promise<void>; unavailableCount: number; unavailable: boolean; onscan(): void; scanning?: boolean } = $props();
  let editing = $state(false);
  let dialog: HTMLDialogElement;
  let search = $state('');
  let detailSearch = $state('');
  let detailLimit = $state(25);
  let keepBusy = $state(false);
  let goal = $state('');
  let selected = $state('');
  let quantity = $state<number | undefined>(1);
  let reserves = $state<Record<string, number>>({});
  let formError = $state<string | null>(null);
  let names = $derived(new Map([...owned.values()].map(row => [row.slug, row.name])));
  // Native says what can be kept: unranked market items, a fish by the fish
  // rather than its sizes. Without its answer the editor still works.
  let choices = $derived((controller.state?.protectable ?? keepable(owned.values(), market)).map(slug => ({ slug, name: names.get(slug) ?? slug })).sort((a, b) => a.name.localeCompare(b.name)));
  let filteredChoices = $derived(choices.filter(row => row.name.toLowerCase().includes(search.toLowerCase())));
  // The saved goal reads as unresolved whenever native says so, even while
  // the market still lists the set: choosing it again cannot save.
  let unresolvedGoal = $derived(controller.state?.goal_unresolved ? controller.savedPlan?.goal ?? null : null);
  let goalOptions = $derived([
    { value: '', label: t('keep.noGoal') },
    ...(goal && !market?.set_to_parts?.[goal] ? [{ value: goal, label: t('keep.recipeUnresolved', { goal }) }] : []),
    ...Object.entries(market?.set_to_parts ?? {}).sort((a, b) => a[1].name.localeCompare(b[1].name)).map(([slug, set]) => ({ value: slug,
      label: slug === unresolvedGoal ? t('keep.recipeUnresolved', { goal: set.name }) : set.name })),
  ]);
  let itemOptions = $derived([{ value: '', label: t('keep.chooseItem') }, ...filteredChoices.map(row => ({ value: row.slug, label: row.name }))]);
  let goalName = $derived(controller.savedPlan?.goal ? (market?.set_to_parts?.[controller.savedPlan.goal]?.name ?? controller.savedPlan.goal) : null);
  let manualCount = $derived(Object.keys(controller.savedPlan?.reserves ?? {}).length);
  let conflicts = $derived(controller.state?.conflicts ?? false);
  // Listings past the copies owned on a scan the app vouches for only in
  // part: advice to check in My orders, never a claim that they conflict.
  let mayConflict = $derived(!conflicts && (controller.state?.may_conflict ?? false));
  // Listings nothing measured are no proof the rules hold, so the status
  // stays short of Applied, as My orders says they were not checked.
  let listingsUnchecked = $derived(controller.state?.listings_unchecked ?? false);
  // Some listings were listed or raised since the scan: the rest were
  // checked, and the status says how many, as My orders does.
  let someChecked = $derived.by(() => {
    const checked = controller.state?.listings_checked;
    return checked && checked.count < checked.of ? checked : null;
  });
  let goalUnresolved = $derived(!!controller.state?.goal_unresolved);
  let keepRules = $derived([
    t('keep.copiesRule', { count: reserveCopies }),
    t('keep.leveledOut'),
    ...(controller.savedPlan ? [goalName ? t('keep.partsFor', { set: goalName }) : t('keep.noGoal'), t('keep.extraRules', { count: manualCount })] : []),
  ].join(' · '));
  let invalidInventory = $derived(controller.error?.includes('Inventory quantities are invalid') ?? false);
  async function changeKeep(input: HTMLInputElement) {
    keepBusy = true;
    try { await onsetKeep(input); }
    finally { keepBusy = false; }
  }
  // Unranked copies by item, each rank's copies beside them; a rank keeps
  // the copies in use.
  let detailRows = $derived([
    ...Object.entries(controller.state?.items ?? {}).map(([slug, row]) => ({ key: slug, name: names.get(slug) ?? slug, row })),
    ...Object.entries(controller.state?.ranked ?? {}).flatMap(([slug, ranks]) => Object.entries(ranks).map(([rank, row]) => ({ key: `${slug}||${rank}`, name: `${names.get(slug) ?? slug} · ${tierText(Number(rank), null)}`, row }))),
  ].filter(({ name }) => name.toLowerCase().includes(detailSearch.toLowerCase())).sort((a, b) => a.name.localeCompare(b.name)));
  function edit() {
    reserves = { ...controller.savedPlan?.reserves };
    goal = controller.savedPlan?.goal ?? '';
    formError = null;
    editing = true;
    dialog.showModal();
  }
  function reserve() {
    if (!selected || quantity == null || !Number.isSafeInteger(quantity) || quantity < 0 || quantity > MAX_PROTECTED) {
      formError = t('keep.quantityRange'); return;
    }
    const next = { ...reserves };
    if (quantity === 0) delete next[selected]; else next[selected] = quantity;
    reserves = next;
    formError = null;
  }
  // A blocked listing asks for the editor; every view keeps its own copy of
  // this section mounted, so only the one on screen opens.
  let section: HTMLElement;
  let editRequestsSeen = untrack(() => controller.editRequests);
  $effect(() => {
    const requests = controller.editRequests;
    if (requests === editRequestsSeen) return;
    editRequestsSeen = requests;
    if (section.checkVisibility() && !dialog.open) untrack(edit);
  });
  async function save() {
    if (await controller.save({ reserves, goal: goal || null })) { editing = false; dialog.close(); }
  }
</script>

{#if unavailable && !controller.loading}
  <section class="ui-notice ui-stack" data-tone="bad" role="alert">
    <strong>{t('keep.cannotCalculate')}</strong>
    <p>{controller.error ?? t('keep.notApplied')}</p>
    <div class="ui-toolbar"><button class="btn primary" disabled={scanning || controller.saving} onclick={() => invalidInventory ? onscan() : controller.refresh()}>{t(invalidInventory ? 'keep.scanAgain' : 'keep.recheck')}</button></div>
    <p class="muted">{t('keep.notEmpty')}</p>
  </section>
{:else if goalUnresolved && !controller.loading}
  <p class="ui-notice" data-tone="bad" role="status">{t('keep.goalUnresolved', { set: goalName ?? '' })} <button class="btn" onclick={edit} {@attach busy(() => controller.saving)}>{t('listing.action.reviewGoal')}</button></p>
  <!-- A listing conflict is its own problem; the goal notice does not hide it. -->
  {#if conflicts}<p class="ui-notice" data-tone="warn">{t('keep.conflicts')}</p>{:else if mayConflict}<p class="ui-notice">{t('keep.mayConflict')}</p>{/if}
{:else if conflicts && !controller.loading}
  <p class="ui-notice" data-tone="warn">{t('keep.conflicts')}</p>
{:else if mayConflict && !controller.loading}
  <p class="ui-notice">{t('keep.mayConflict')}</p>
{:else if unavailableCount && !controller.loading}
  <p class="ui-notice" data-tone="warn">{t('keep.unavailable', { count: unavailableCount })} <button class="btn" onclick={() => controller.refresh()}>{t('keep.recheck')}</button></p>
{/if}
<!-- One line while healthy: problems already surface as the notices above, so
     the settings themselves stay quiet. Details open below the line. -->
<section class="keeping" aria-label={t('keep.title')} bind:this={section}>
  <h3>{t('keep.title')}</h3>
  <p class="keep-rules">{keepRules}</p>
  {#if keepError}<p class="ui-notice" data-tone="bad" role="alert">{keepError}</p>{/if}
  <p class={['keep-status', { verified: !conflicts && !mayConflict && !listingsUnchecked && !someChecked && !goalUnresolved && !unavailable && !unavailableCount && !!controller.state && !controller.loading && !controller.error }]}>{t(controller.loading ? 'keep.checking' : unavailable ? 'keep.waitingValid' : conflicts || goalUnresolved ? 'keep.needsReview' : mayConflict ? 'keep.mayNeedCheck' : listingsUnchecked ? (controller.state?.unchecked_why === 'inventory_changed' ? 'keep.inventoryChanged' : 'keep.listingsUnchecked') : someChecked ? (someChecked.count === 0 ? 'keep.listingsNoneChecked' : 'keep.listingsSomeChecked') : unavailableCount ? 'keep.appliedKnown' : controller.state ? 'keep.applied' : 'keep.waitingInventory', someChecked ? { count: someChecked.count, total: someChecked.of } : undefined)}</p>
  <details>
    <summary>{t('keep.details')}</summary>
    <div class="ui-toolbar"><button class="btn" onclick={() => controller.refresh()} disabled={controller.loading || controller.saving}>{t(controller.loading ? 'keep.checking' : 'keep.recheck')}</button>
    {#if account}<button class="btn" onclick={onconnect}>{t(account === 'locked' ? 'keep.unlock' : 'keep.signIn')}</button>{/if}</div>
    <p class="muted">{t('keep.detailsNote')}</p>
    {#if controller.error && !unavailable}<p class="ui-notice" data-tone="bad">{controller.error}</p>{/if}
    {#if controller.state?.issues.length}<ul class="ui-notice" data-tone="warn">{#each controller.state.issues as issue}<li>{issue}</li>{/each}</ul>{/if}
    {#if controller.state && (Object.keys(controller.state.items).length || Object.keys(controller.state.ranked ?? {}).length)}
      <label class="ui-field">{t('keep.findInDetails')}<input class="ui-input" type="search" bind:value={detailSearch} oninput={() => detailLimit = 25} /></label>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users must reach every quantity column.) -->
      <div class="wrap tw" role="region" aria-label={t('keep.allocation')} tabindex="0">
        <table class="tw"><thead><tr><th class="l">{t('keep.col.item')}</th><th>{t('keep.col.own')}</th><th>{t('keep.col.keep')}</th><th>{t('keep.col.listed')}</th><th>{t('keep.col.canSell')}</th></tr></thead>
        <tbody>{#each detailRows.slice(0, detailLimit) as { key, name, row } (key)}<tr><td class="l">{name}</td><td>{row.owned}</td><td>{row.protected}</td><td>{row.listed ?? t('keep.unknown')}</td><td>{row.available ?? (row.estimated == null ? t('keep.unavailableCell') : t('keep.estimated', { count: row.estimated }))}</td></tr>{/each}</tbody></table>
      </div>
      <div class="ui-toolbar"><span class="muted">{t('keep.showing', { shown: Math.min(detailLimit, detailRows.length), count: detailRows.length })}</span>{#if detailRows.length > detailLimit}<button class="btn" onclick={() => detailLimit += 25}>{t('keep.showMore')}</button>{/if}</div>
    {/if}
  </details>
  <button class="btn xs change" onclick={edit} {@attach busy(() => controller.saving)}>{t('keep.change')}</button>
</section>
<dialog bind:this={dialog} class="keep-dialog" aria-labelledby="keep-title" onclose={() => editing = false} onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); if (!controller.saving && !keepBusy) dialog.close(); } }} oncancel={(event) => { if (controller.saving || keepBusy) event.preventDefault(); }}>
  <header class="keep-head"><h2 id="keep-title">{t('keep.title')}</h2></header>
  <div class="ui-stack">
    <p>{t('keep.chooseOnce')}</p>
    <label class="ui-field">{t('keep.copiesOfEvery')}
      <input class="ui-input" type="number" min="0" max={MAX_PROTECTED} step="1" value={reserveCopies} {@attach busy(() => controller.saving || keepBusy)} onchange={(e) => void changeKeep(e.currentTarget)} />
    </label>
    <p class="muted">{t('keep.leveledNote')}</p>
  {#if editing}
    <div class="ui-stack">
      {#if !controller.savedPlan}<p class="ui-notice" data-tone="bad">{t('keep.notLoaded')}</p>{/if}
      <div class="ui-field"><span>{t('keep.partsForSet')}</span>
        <Select label={t('keep.partsForSet')} value={goal} options={goalOptions} onchange={(next) => (goal = next)} disabled={controller.saving} />
      </div>
      <label class="ui-field">{t('keep.findOwned')}<input class="ui-input" type="search" bind:value={search} placeholder={t('keep.searchPlaceholder')} /></label>
      <div class="ui-toolbar keep-fields">
        <div class="ui-field"><span>{t('keep.itemToKeep')}</span>
          <Select label={t('keep.itemToKeep')} value={selected} options={itemOptions} onchange={(next) => (selected = next)} disabled={controller.saving} />
        </div>
        <label class="ui-field">{t('keep.extraCopies')}
          <input class="ui-input" type="number" min="0" max={MAX_PROTECTED} step="1" bind:value={quantity} {@attach busy(() => controller.saving)} onkeydown={(event) => { if (event.key === 'Enter' && !event.isComposing) { event.preventDefault(); reserve(); } }} />
        </label>
        <button class="btn lg" onclick={reserve} {@attach busy(() => controller.saving)}>{t('keep.setQuantity')}</button>
      </div>
      {#each Object.entries(reserves) as [slug, count], index (slug)}
        <div class="ui-toolbar"><span>{names.get(slug) ?? slug} ×{count}</span><button class="btn ghost xs remove-rule" {@attach busy(() => controller.saving)} onclick={() => {
          const next = { ...reserves }; delete next[slug]; reserves = next;
          // The row is gone; the next rule's Remove, or the item picker, takes focus.
          focusLater(() => {
            const left = [...dialog.querySelectorAll<HTMLElement>('.remove-rule')];
            return left[Math.min(index, left.length - 1)] ?? dialog.querySelector<HTMLElement>(`[aria-label="${CSS.escape(t('keep.itemToKeep'))}"], .ui-select`);
          });
        }}>{t('keep.remove', { item: names.get(slug) ?? slug })}</button></div>
      {/each}
      {#if formError}<p class="ui-notice" data-tone="bad" role="alert">{formError}</p>{/if}
      <div class="ui-toolbar keep-actions"><button class="btn ghost" {@attach busy(() => controller.saving || keepBusy)} onclick={() => dialog.close()}>{t('keep.cancel')}</button><button class="btn primary" onclick={save} {@attach busy(() => controller.saving || keepBusy)}>{t(controller.saving ? 'keep.saving' : 'keep.save')}</button></div>
    </div>
  {/if}
    {#if controller.error}<p class="ui-notice" data-tone="bad" role="alert">{controller.error}</p>{/if}
  </div>
</dialog>

<style>
  details > * + * { margin-top: var(--s3); }
  p, ul { margin-bottom: 0; }
  .ui-input { max-width: 100%; }
  input[type="number"] { width: 8rem; }
  h3, p { margin: 0; }
  details > * + p { margin-top: var(--s2); }
  /* A line, not a panel: faded rules above and below, like the other one-line strips under a view title. */
  .keeping { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s3); min-width: 0; padding: var(--s1) 0; border-block: 1px var(--rule) var(--hairline); font-size: var(--text-control); }
  .keeping h3 { font: 500 var(--text-caption)/var(--leading-control) var(--font-ui); letter-spacing: 0.14em; text-transform: uppercase; color: var(--muted); }
  .keep-rules { min-width: 0; overflow-wrap: anywhere; }
  /* Expanded quantities get a full row without moving the keep-rule controls apart. */
  .keeping > details { min-width: 0; margin-left: 0; }
  .keeping > details[open] { flex: 1 0 100%; order: 1; margin-left: 0; }
  .keeping > details[open] ~ .change { margin-left: 0; }
  .keep-status { color: var(--muted); }
  .keep-status.verified { color: var(--good); }
  .keep-dialog { width: min(40rem, calc(100vw - var(--s6))); max-height: calc(100dvh - var(--s6)); overflow: auto; padding: var(--s5); background: var(--panel); color: var(--fg); border: 1px solid var(--border); }
  .keep-dialog::backdrop { background: var(--scrim); }
  /* Dialog titles are rails, as in listing review. */
  .keep-head { margin: calc(-1 * var(--s5)) calc(-1 * var(--s5)) var(--s4); padding: var(--s2) var(--s5); background: var(--rail-bg); color: var(--rail-fg); box-shadow: inset 0 2px 0 var(--rail-edge); }
  .keep-head h2 { margin: 0; font: 500 var(--text-caption)/1.6 var(--font-ui); letter-spacing: 0.16em; text-transform: uppercase; }
  /* The add-rule row mixes labelled fields with a button: bottom-align and give the button the field height. */
  .keep-fields { align-items: flex-end; }
  /* Dialog actions sit bottom-right, secondary before primary. */
  .keep-actions { justify-content: flex-end; }
  table { min-width: 40rem; }
</style>
