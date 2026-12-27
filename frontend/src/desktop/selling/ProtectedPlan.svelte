<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { busy, focusLater } from '../../ui/keyboard-actions';
  import type { Market, OwnedRecord } from '../../contracts/data';
  import type { KeepSettings } from '../../contracts/protection';
  import { coveredByEvery, everyUnranked, keepable, type ProtectionController } from './protection.svelte';
  import { steadyNumber } from '../../ui/steady-number';
  import Select from '../../ui/Select.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import { slugName } from '../../domain/listing-plan';
  import { t } from '../../i18n/i18n.svelte';
  import { keepCopies, MAX_PROTECTED } from '../../domain/limits';
  import { tierText } from '../../ui/format';
  let { controller, owned, market, onconnect, account = null, reserveCopies, unavailableCount, unavailable, onscan, scanning = false }: { controller: ProtectionController; owned: Map<string, OwnedRecord>; market: Market | null; onconnect(): void; account?: 'signed-out' | 'locked' | null; reserveCopies: number | null; unavailableCount: number; unavailable: boolean; onscan(): void; scanning?: boolean } = $props();
  let editing = $state(false);
  let dialog: HTMLDialogElement;
  let search = $state('');
  let detailSearch = $state('');
  let detailLimit = $state(25);
  let copies = $state<number | null | undefined>(0);
  let keepRanked = $state(false);
  let goal = $state('');
  let rules = $state<Array<{ slug: string; count: number | null | undefined; untouched?: boolean }>>([]);
  // The stored settings the draft started from; null when they were not read.
  let saved = $state.raw<KeepSettings | null>(null);
  // The player's word that stored rules and a goal nobody can read may go.
  let replaceUnreadable = $state(false);
  let rulesOpen = $derived(!!saved?.plan || replaceUnreadable);
  /** The field the message belongs to: a rule's is its item. */
  let formError = $state<{ at: 'copies' | 'save' | { rule: string }; message: string } | null>(null);
  let copiesInput = $state<HTMLInputElement>();
  let searchInput = $state<HTMLInputElement>();
  let suggested = $state(false);
  let suggestion: number | null = null;
  let changeButton = $state<HTMLButtonElement>();
  let names = $derived(new Map([...owned.values()].map(row => [row.slug, row.name])));
  // An item the market data dropped has no name here, but its rule stays.
  const nameOf = (slug: string) => names.get(slug) ?? slugName(slug);
  // Native says what can be kept: unranked market items, a fish by the fish
  // rather than its sizes. Without its answer the editor still works.
  let choices = $derived((controller.state?.protectable ?? keepable(owned.values(), market)).map(slug => ({ slug, name: nameOf(slug) })).sort((a, b) => a.name.localeCompare(b.name)));
  let filteredChoices = $derived(choices.filter(row => row.name.toLowerCase().includes(search.toLowerCase())));
  // The saved goal reads as unresolved whenever native says so, even while
  // the market still lists the set: choosing it again cannot save.
  let unresolvedGoal = $derived(controller.state?.goal_unresolved ? controller.savedPlan?.goal ?? null : null);
  let goalOptions = $derived([
    { value: '', label: t('keep.goalNone') },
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
    ...(reserveCopies === null ? [] : [t(controller.savedRanked && reserveCopies > 0 ? 'keep.copiesRuleRanked' : 'keep.copiesRule', { count: reserveCopies })]),
    t('keep.leveledOut'),
    ...(controller.savedPlan ? [goalName ? t('keep.partsFor', { set: goalName }) : t('keep.noGoal'), t('keep.itemRuleCount', { count: manualCount })] : []),
  ].join(' · '));
  let invalidInventory = $derived(controller.error?.includes('Inventory quantities are invalid') ?? false);
  // Unranked copies by item, each rank's copies beside them; a rank keeps
  // the copies in use, and spares when the player keeps ranked copies too.
  let detailRows = $derived([
    ...Object.entries(controller.state?.items ?? {}).map(([slug, row]) => ({ key: slug, name: nameOf(slug), row })),
    ...Object.entries(controller.state?.ranked ?? {}).flatMap(([slug, ranks]) => Object.entries(ranks).map(([rank, row]) => ({ key: `${slug}||${rank}`, name: `${nameOf(slug)} · ${tierText(Number(rank), null)}`, row }))),
  ].filter(({ name }) => name.toLowerCase().includes(detailSearch.toLowerCase())).sort((a, b) => a.name.localeCompare(b.name)));
  // The draft starts from the stored settings themselves, a local read, so the
  // editor never opens on less than what is stored while quantities wait.
  let opening = false;
  async function edit(suggest: number | null = null) {
    if (opening || dialog.open) return;
    opening = true;
    await read(suggest);
    editing = true;
    await tick();
    opening = false;
    // The player may have moved to another view, which has its own editor.
    if (!section || section.checkVisibility?.() === false) editing = false;
    else dialog.showModal();
  }
  async function read(suggest: number | null) {
    suggestion = suggest;
    saved = await controller.readSettings();
    // Only over a stored 0: a count the player chose, or one that cannot be
    // read, is theirs to change.
    suggested = suggest !== null && saved?.keep_copies === 0;
    copies = suggested ? suggest : saved?.keep_copies;
    // A choice that cannot be read starts ticked, so saving something else
    // never offers a ranked copy the player asked to keep.
    keepRanked = saved ? saved.keep_ranked ?? true : false;
    rules = Object.entries(saved?.plan?.reserves ?? {}).map(([slug, count]) => ({ slug, count }));
    goal = saved?.plan?.goal ?? '';
    replaceUnreadable = false;
    search = '';
    formError = null;
  }
  async function retry() {
    await read(suggestion);
    if (saved) focusLater(() => copiesInput);
  }
  const ruleField = (slug: string) => dialog?.querySelector<HTMLInputElement>(`[data-rule="${CSS.escape(slug)}"]`);
  const itemField = () => dialog?.querySelector<HTMLElement>(`.ui-select[aria-label="${CSS.escape(t('keep.itemToKeep'))}"]`);
  // Choosing an item is the rule: it joins the list keeping one more copy than
  // is kept without it, and the cursor goes to its quantity. An item that has
  // a rule keeps its own.
  function choose(slug: string) {
    if (!slug) return;
    if (!rules.some(rule => rule.slug === slug)) rules = [{ slug, count: start(slug), untouched: true }, ...rules];
    focusLater(() => {
      const field = ruleField(slug);
      field?.select();
      field?.closest('li')?.scrollIntoView?.({ block: 'center' });
      return field;
    });
  }
  // A new set or count of every item moves what is kept, and with it a start
  // the player has not changed; a number they typed or saved is theirs.
  function restart() {
    rules = rules.map(rule => rule.untouched ? { ...rule, count: start(rule.slug) } : rule);
  }
  // After one rule comes the next item, so several go in without the pointer.
  function next(slug: string, count: number | null | undefined) {
    if (keepCopies(count) === null) { refuse({ rule: slug }, t('keep.wholeQuantity')); return; }
    searchInput?.focus();
    searchInput?.select();
  }
  const unranked = (slug: string, copiesOf: (row: OwnedRecord) => number) => [...owned.values()].reduce((sum, row) => row.slug === slug && row.rank == null ? sum + copiesOf(row) : sum, 0);
  const setNeeds = (slug: string, set: string | null) => (market?.set_to_parts?.[set ?? '']?.parts ?? []).reduce((sum, part) => part.slug === slug ? sum + (part.quantity ?? 0) : sum, 0);
  const rankedCopies = (slug: string) => [...owned.values()].reduce((sum, row) => row.slug === slug && row.rank != null ? sum + row.count : sum, 0);
  const everyCopies = (slug: string) => everyUnranked(keepCopies(copies) ?? saved?.keep_copies ?? 0, keepRanked, rankedCopies(slug));
  // Copies that cannot be sold whatever the rules say. Past Copies of every
  // item, native's count is these plus the saved rule and set parts, and it
  // also knows the trades since the scan.
  function untradeable(slug: string): number {
    const row = controller.state?.items[slug], plan = controller.state?.plan;
    const leveled = unranked(slug, row => Math.min(row.leveled ?? 0, row.count));
    if (!row || !plan || row.protected <= everyUnranked(saved?.keep_copies ?? 0, saved?.keep_ranked ?? false, rankedCopies(slug))) return leveled;
    return Math.max(leveled, row.protected - (plan.reserves[slug] ?? 0) - setNeeds(slug, plan.goal));
  }
  // What the item keeps on top of its own rule.
  const onTop = (slug: string) => untradeable(slug) + setNeeds(slug, goal);
  const held = (slug: string) => controller.state?.items[slug]?.owned ?? unranked(slug, row => row.count);
  const allKept = (slug: string) => onTop(slug) >= held(slug);
  // The smallest rule that keeps one more copy. When every copy is kept
  // already, the most a rule can keep: it changes nothing now, but holds the
  // item the player picked if the count of every item drops. A rule past the
  // copies owned reads as a conflict, so 0 when leveled copies and set parts
  // take them all. Native's rule, pinned by
  // tests/fixtures/keep-settings/new-rule-start.json.
  const start = (slug: string) => allKept(slug) ? 0 : Math.min(Math.max(everyCopies(slug), onTop(slug)) + 1, held(slug), MAX_PROTECTED) - onTop(slug);
  function covered(slug: string, count: number | null | undefined): boolean {
    const every = keepCopies(copies) && everyCopies(slug), rule = keepCopies(count);
    return !!every && !!rule && coveredByEvery(every, onTop(slug), rule);
  }
  // An item the market data dropped: native keeps its rule as it is and
  // refuses a new quantity for it, so the row offers only Remove.
  const offMarket = (slug: string) => !!market && !market.items[slug];
  const errorAt = (slug: string) => typeof formError?.at === 'object' && formError.at.rule === slug;
  function refuse(at: NonNullable<typeof formError>['at'], message: string) {
    formError = { at, message };
    if (at !== 'save') (at === 'copies' ? copiesInput : ruleField(at.rule))?.focus();
    void tick().then(() => dialog.querySelector('#keep-error')?.scrollIntoView?.({ block: 'nearest' }));
  }
  // A blocked listing asks for the editor; every view keeps its own copy of
  // this section mounted, so only the one on screen opens.
  let section: HTMLElement;
  let editRequestsSeen = untrack(() => controller.editRequests);
  $effect(() => {
    const requests = controller.editRequests;
    if (requests === editRequestsSeen) return;
    editRequestsSeen = requests;
    if (section.checkVisibility?.() !== false) void untrack(() => edit(controller.suggestCopies));
  });
  async function save() {
    if (controller.saving || !saved) return;
    const count = keepCopies(copies);
    if (count === null) { refuse('copies', t('keep.wholeQuantity')); return; }
    const reserves: Record<string, number> = {};
    for (const rule of rulesOpen ? rules : []) {
      const kept = offMarket(rule.slug) ? rule.count ?? null : keepCopies(rule.count);
      if (kept === null) { refuse({ rule: rule.slug }, t('keep.wholeQuantity')); return; }
      if (kept > 0) reserves[rule.slug] = kept;
    }
    formError = null;
    const plan = rulesOpen ? { reserves, goal: goal || null } : null;
    const keep = count === saved.keep_copies ? null : count;
    const ranked = keepRanked === saved.keep_ranked ? null : keepRanked;
    if (!plan && keep === null && ranked === null) { dialog.close(); return; }
    const refused = await controller.save(plan, keep, ranked);
    if (refused !== null) refuse('save', refused);
    else dialog.close();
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
  <p class="ui-notice" data-tone="bad" role="status">{t('keep.goalUnresolved', { set: goalName ?? '' })} <button class="btn" onclick={() => edit()} {@attach busy(() => controller.saving)}>{t('listing.action.reviewGoal')}</button></p>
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
  <button class="btn xs change" bind:this={changeButton} onclick={() => edit()} {@attach busy(() => controller.saving)}>{t('keep.change')}</button>
</section>
{#snippet problem()}<p id="keep-error" class="ui-notice problem" data-tone="bad" role="alert">{formError?.message}</p>{/snippet}
<dialog bind:this={dialog} class="keep-dialog" aria-labelledby="keep-title" onclose={() => { editing = false; formError = null; focusLater(() => changeButton, { ifDropped: true }); }} onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); if (!controller.saving) dialog.close(); } }} oncancel={(event) => { if (controller.saving) event.preventDefault(); }}>
  <header class="keep-head"><h2 id="keep-title">{t('keep.title')}</h2></header>
  <div class="ui-stack">
  {#if editing}
  {#if saved}
    <p>{t('keep.chooseOnce')}</p>
    <label class="ui-field">{t('keep.copiesOfEvery')}
      <input class="ui-input" type="number" min="0" max={MAX_PROTECTED} step="1" bind:this={copiesInput} bind:value={copies} aria-invalid={formError?.at === 'copies' || undefined} aria-describedby={formError?.at === 'copies' ? 'keep-error' : suggested ? 'keep-suggested' : undefined} {@attach busy(() => controller.saving)} {@attach steadyNumber} oninput={() => { suggested = false; restart(); if (formError?.at === 'copies') formError = null; }} onkeydown={(event) => { if (event.key === 'Enter' && !event.isComposing) { event.preventDefault(); if (!event.repeat) void save(); } }} />
    </label>
    {#if formError?.at === 'copies'}{@render problem()}{:else if suggested}<p id="keep-suggested">{t('keep.suggested')}</p>{:else if saved.keep_copies === null}<p class="ui-notice" data-tone="bad">{t('keep.countUnread')}</p>{/if}
    <p class="muted">{t('keep.everyNote')}</p>
    <label class="ui-setting-check"><input type="checkbox" bind:checked={keepRanked} aria-describedby="keep-ranked" onchange={restart} {@attach busy(() => controller.saving)} /><span>{t('keep.rankedToo')}</span></label>
    {#if saved.keep_ranked === null}<p class="ui-notice" data-tone="bad">{t('keep.rankedUnread')}</p>{/if}
    <p id="keep-ranked">{t(keepRanked ? 'keep.rankedCovered' : 'keep.rankedNote')}</p>
    {#if !saved.plan}
      <div class="ui-notice ui-stack" data-tone="bad">
        <p>{t('keep.notLoaded')}</p>
        <label class="ui-setting-check"><input type="checkbox" bind:checked={replaceUnreadable} {@attach busy(() => controller.saving)} /><span>{t('keep.replaceSaved')}</span></label>
      </div>
    {/if}
    {#if rulesOpen}
      <div class="ui-field"><span>{t('keep.partsForSet')}</span>
        <Select label={t('keep.partsForSet')} value={goal} options={goalOptions} onchange={(next) => { goal = next; restart(); }} disabled={controller.saving} />
      </div>
      <label class="ui-field">{t('keep.findOwned')}<input class="ui-input" type="search" bind:this={searchInput} bind:value={search} placeholder={t('keep.searchPlaceholder')} /></label>
      <div class="ui-field"><span>{t('keep.itemToKeep')}</span>
        <Select label={t('keep.itemToKeep')} value="" options={itemOptions} onchange={choose} disabled={controller.saving} />
      </div>
      <p class="muted">{t('keep.largerNumber')}</p>
      {#if rules.length}
        <ul class="rules" aria-label={t('keep.itemRules')}>
          {#each rules as rule, index (rule.slug)}
            <li>
              <span class="rule-name">{nameOf(rule.slug)}{#if offMarket(rule.slug)}{' '}<span class="numeric">×{rule.count}</span>{/if}</span>
              {#if !offMarket(rule.slug)}
                <label class="ui-field rule-copies">{t('keep.copiesToKeep')}
                  <input class="ui-input" type="number" min="0" max={MAX_PROTECTED} step="1" data-rule={rule.slug} aria-label={t('keep.copiesToKeepOf', { item: nameOf(rule.slug) })} bind:value={rule.count} aria-invalid={errorAt(rule.slug) || undefined} aria-describedby={errorAt(rule.slug) ? 'keep-error' : undefined} {@attach busy(() => controller.saving)} {@attach steadyNumber} oninput={() => { rule.untouched = false; if (errorAt(rule.slug)) formError = null; }} onkeydown={(event) => { if (event.key === 'Enter' && !event.isComposing) { event.preventDefault(); if (!event.repeat) next(rule.slug, rule.count); } }} />
                </label>
              {/if}
              <button class="btn ghost xs remove-rule" aria-label={t('keep.remove', { item: nameOf(rule.slug) })} {@attach busy(() => controller.saving)} onclick={() => {
                if (errorAt(rule.slug)) formError = null;
                rules = rules.filter(other => other.slug !== rule.slug);
                // The row is gone; the next rule's Remove, or the item picker, takes focus.
                focusLater(() => {
                  const left = [...(dialog?.querySelectorAll<HTMLElement>('.remove-rule') ?? [])];
                  return left[Math.min(index, left.length - 1)] ?? itemField();
                });
              }}>{t('keep.removeRule')}</button>
              {#if offMarket(rule.slug)}<p class="rule-note">{t('keep.offMarket')}</p>{:else if covered(rule.slug, rule.count)}<p class="rule-note">{t('keep.covered')}</p>{:else if allKept(rule.slug)}<p class="rule-note">{t('keep.allKept')}</p>{/if}
              {#if errorAt(rule.slug)}<div class="rule-note">{@render problem()}</div>{/if}
            </li>
          {/each}
        </ul>
      {/if}
    {/if}
    {#if formError?.at === 'save'}{@render problem()}{/if}
  {:else}
    <RetryNotice message={t('keep.readFailed')} onretry={retry} />
  {/if}
    <div class="ui-toolbar keep-actions"><button class="btn ghost" {@attach busy(() => controller.saving)} onclick={() => dialog.close()}>{t('keep.cancel')}</button>{#if saved}<button class="btn primary" onclick={save} {@attach busy(() => controller.saving)}>{t(controller.saving ? 'keep.saving' : 'keep.save')}</button>{/if}</div>
  {/if}
    <!-- A setting that cannot be read is said where it is edited, once. -->
    {#if controller.error && saved?.plan && saved.keep_copies !== null && saved.keep_ranked !== null}<p class="ui-notice" data-tone="bad" role="alert">{controller.error}</p>{/if}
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
  /* In a short window the sentences run on, so a longer language takes no
     line of its own for the name. */
  @media (min-width: 901px) and (max-height: 720px) {
    .keeping:not(:has(> details[open])) { display: block; padding-block: 2px; }
    .keeping:not(:has(> details[open])) > * { display: inline; margin-right: var(--s3); }
    .keeping:not(:has(> details[open])) > details { display: inline-block; }
  }
  .keep-status.verified { color: var(--good); }
  .keep-dialog { width: min(40rem, calc(100vw - var(--s6))); max-height: calc(100dvh - var(--s6)); overflow: auto; padding: var(--s5); background: var(--panel); color: var(--fg); border: 1px solid var(--border); }
  .keep-dialog::backdrop { background: var(--scrim); }
  /* Dialog titles are rails, as in listing review. */
  .keep-head { margin: calc(-1 * var(--s5)) calc(-1 * var(--s5)) var(--s4); padding: var(--s2) var(--s5); background: var(--rail-bg); color: var(--rail-fg); box-shadow: inset 0 2px 0 var(--rail-edge); }
  .keep-head h2 { margin: 0; font: 500 var(--text-caption)/1.6 var(--font-ui); letter-spacing: 0.16em; text-transform: uppercase; }
  .rules { margin: 0; padding: 0; list-style: none; }
  .rules li { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s3); padding: var(--s2) 0; border-top: 1px var(--rule) var(--hairline); }
  .rules li:last-child { border-bottom: 1px var(--rule) var(--hairline); }
  .rule-name { flex: 1 1 10rem; min-width: 0; overflow-wrap: anywhere; }
  .rule-copies { flex-direction: row; align-items: center; gap: var(--s2); color: var(--muted); }
  .rules input[type="number"] { width: 6rem; }
  .rule-note { flex: 1 0 100%; color: var(--muted); font-size: var(--text-control); }
  .problem { scroll-margin: var(--s4); }
  /* Dialog actions sit bottom-right, secondary before primary. */
  .keep-actions { justify-content: flex-end; }
  table { min-width: 40rem; }
</style>
