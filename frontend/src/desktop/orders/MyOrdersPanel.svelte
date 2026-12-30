<script lang="ts">
  import { fitTable } from '../../ui/table-fit';
  import { searchShortcut } from '../../ui/keyboard.svelte';
  import { busy as waiting, focusLater, roving } from '../../ui/keyboard-actions';
  import { untrack, type Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import type { ActivityLog } from '../shell/activity.svelte';
  import type { OrdersController } from './controller.svelte';
  import Toast from '../../ui/Toast.svelte';
  import ItemArt from '../../ui/ItemArt.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import SlowToSell from '../../ui/SlowToSell.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import { MAX_PLATINUM } from '../../domain/limits';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import Missing from '../../ui/Missing.svelte';
  import { steadyNumber } from '../../ui/steady-number';
  let { controller, marketStaleness = null, banner, activity }: {
    /** The shell's orders, which outlive this view and are read before it opens. */
    controller: OrdersController;
    /** Age of the market snapshot, e.g. "3 d ago"; null when unknown. The snapshot can lag
     *  far behind its usual three-hour cadence, so its age is shown, not assumed. */
    marketStaleness?: string | null;
    banner?: Snippet;
    activity?: ActivityLog;
  } = $props();

  // Rows on screen but not freshly confirmed (refreshing, or the refresh
  // failed): they stay readable, and changes wait for a confirmed list.
  let unconfirmed = $derived(controller.phase !== 'done');
  // Before the first answer the listings are unknown, which is not none; an
  // answer of none stays known through a refresh, until the session closes.
  let answered = $state(false);
  $effect(() => { if (controller.phase === 'done') answered = true; else if (controller.phase === 'locked') answered = false; });
  let unknown = $derived(unconfirmed && !answered && controller.orders.length === 0);
  let waitingForFirst = $derived(unknown && (controller.phase === 'loading' || controller.phase === 'idle'));
  // Retained quotes outlive the moment they describe once the view is left and
  // revisited, so the rail says when they were taken.
  // Listings listed or raised since the scan: the rest were measured, and
  // the line says how many whatever else it reports, as the Keep status does.
  let partlyChecked = $derived(controller.measured.of > 0 && controller.measured.count < controller.measured.of);
  let liveAt = $derived(controller.liveTop.checkedAt == null || !controller.livePricesRead ? null
    : new Date(controller.liveTop.checkedAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' }));
  // Live checks report in the status strip's activity cell too, so a check
  // started here is still visible from another view.
  let liveActivity: number | null = null;
  const UNPRICED = { judged: () => '-', unread: () => t('orders.rowUnread'), unjudged: () => t('orders.rowUnjudged') };
  $effect(() => {
    const phase = controller.liveTop.phase;
    const { done, total } = controller.liveTop.progress;
    untrack(() => {
      if (!activity) return;
      if (phase === 'running') {
        if (liveActivity == null) liveActivity = activity.begin(t('orders.liveProgress', { done, total }));
        else activity.progress(liveActivity, t('orders.liveProgress', { done, total }));
      } else if (liveActivity != null) {
        const id = liveActivity;
        liveActivity = null;
        if (phase === 'error') activity.finish(id, t('orders.liveFailedStatus'), 'bad');
        // Only a session change resets a running check; its result was discarded.
        else if (phase === 'idle') activity.finish(id, t('orders.liveStopped'));
        else if (controller.livePricesMissing) activity.finish(id, t('orders.liveMissing', { count: controller.livePricesMissing }), 'bad');
        else activity.finish(id, controller.counts.issues ? t('orders.liveToFix', { count: controller.counts.issues })
          : controller.pricesUnjudged ? t('orders.liveUnjudged', { count: controller.pricesUnjudged }) : t('orders.liveNoIssues'));
      }
    });
  });
  // An error's `about` is `<order id>:<action>`; when the player is done with
  // it, focus returns to that row's control for the action, so a retry is one
  // key away. With no such control left it falls back to the view, never to
  // another of the row's buttons, which may be a delete.
  const ACTION_CONTROL: Record<string, string> = { price: '.price-input, .edit', visibility: '.visbtn', delete: '.delete', fix: 'td.fix button:not(.bad)' };
  function toastSubject(about: string | undefined): HTMLElement | null {
    const enabled = ':not(:disabled)';
    if (about === 'fix-all') return document.querySelector<HTMLElement>(`.fix-all${enabled}`);
    if (about === 'bulk-visibility') return document.querySelector<HTMLElement>(`.bulk-visibility${enabled}`);
    const [id, action] = (about ?? '').split(':');
    const row = [...document.querySelectorAll<HTMLElement>('.orders-table tr[data-row]')].find((el) => el.dataset.row === id);
    if (!row) return null;
    const control = ACTION_CONTROL[action];
    return control ? row.querySelector<HTMLElement>(control.split(', ').map((c) => `${c}${enabled}`).join(', ')) : null;
  }
  function focusIf(node: HTMLElement, should: boolean): void {
    if (should) node.focus();
  }
  // Editing, confirming and deleting replace the buttons in a row; focus
  // follows to the replacement so the keyboard user keeps their place.
  const rowButton = (id: string, cls: string) => () =>
    [...document.querySelectorAll<HTMLElement>(`.orders-table .${cls}[data-order]`)].find((el) => el.dataset.order === id);
  function editPrice(o: Parameters<typeof controller.startEdit>[0]) {
    controller.startEdit(o);
    focusLater(() => {
      const input = rowButton(o.id, 'price-input')() as HTMLInputElement | undefined;
      input?.select();
      return input;
    });
  }
  function cancelEdit(id: string) { controller.editingId = null; focusLater(rowButton(id, 'edit')); }
  async function saveEdit(o: Parameters<typeof controller.saveEdit>[0]) {
    await controller.saveEdit(o);
    if (controller.editingId !== o.id) focusLater(rowButton(o.id, 'edit'));
  }
  function cancelRemove(id: string) { controller.confirmId = null; focusLater(rowButton(id, 'delete')); }
  async function confirmRemove(o: Parameters<typeof controller.removeOne>[0], index: number) {
    await controller.removeOne(o);
    focusLater(() => {
      const rows = [...document.querySelectorAll<HTMLElement>('.orders-table .delete[data-order]')];
      return rowButton(o.id, 'delete')() ?? rows[Math.min(index, rows.length - 1)] ?? document.querySelector<HTMLElement>('.order-search');
    });
  }
  // Why a live price is a dash: not checked yet, the check failed for the
  // row, or nobody is listing; the three must not read alike.
  function liveMissing(live: { error?: string | null } | null | undefined, none: 'orders.live.noAsk' | 'orders.live.noBid'): string {
    return !live ? t('orders.live.unchecked') : live.error ? t('orders.live.failed') : t(none);
  }
</script>

<!-- One table for every listing, with each fix beside the item it repairs.
     Live ask and bid are always reserved, so a live check fills cells instead
     of moving controls. -->
{#snippet tally(count: number, known: boolean, reason: 'orders.countUnknown' | 'orders.issuesUnknown')}
  <span class="n">{#if known}{count}{:else}<Missing reason={t(reason)} />{/if}</span>
{/snippet}

<section class="view-header">
  <h2>{t('orders.title')}</h2>
  <p class="lede">{t('orders.lede')}</p>
  <div class="vh-end">
    {#if controller.phase === 'done' && controller.orders.length > 0}
      <div class="ui-totals" role="group" aria-label={t('orders.summary')}>
        <div class="cell"><span class="k">{t('orders.listed')}</span><span class="v">{controller.counts.sell}{#if controller.listedValue > 0}{' · '}{controller.listedValue.toLocaleString(formatLocale())}<span class="unit">p</span>{/if}</span></div>
        {#if controller.counts.issues > 0}<div class="cell attn"><span class="k">{t('orders.needsFixing')}</span><span class="v">{controller.counts.issues}</span></div>{/if}
      </div>
    {/if}
    <button
      class="btn primary"
      onclick={controller.checkLive}
      disabled={controller.phase !== 'done' || controller.orders.length === 0}
      {@attach waiting(() => controller.liveTop.phase === 'running')}
      title={t('orders.checkLiveTitle')}
    >
      {#if controller.liveTop.phase === 'running'}{t('orders.checkingLive', { done: controller.liveTop.progress.done, total: controller.liveTop.progress.total })}
      {:else if controller.liveTop.phase === 'done'}{t('orders.recheckLive')}
      {:else}{t('orders.checkLive')}{/if}
    </button>
  </div>
</section>
{@render banner?.()}

<section class="wrap tw orders" aria-label={t('orders.listingsLabel')}>
  <div class="rail">
    <h3>{t('orders.listings')}</h3>
    {#if !waitingForFirst}<span class="exp">
      {#if controller.phase === 'loading' || controller.phase === 'idle'}{t('orders.refreshing')}
      {:else if controller.phase === 'locked'}{t(controller.authCode === 'needs_login' ? 'orders.signedOut' : 'orders.unlockRequired')}
      {:else if controller.phase === 'error'}{t('orders.couldNotLoad')}
      {:else if controller.counts.issues === 0 && controller.queue.length > 0}{t('orders.mayNeedAttention', { count: controller.queue.length })}
      {:else if controller.queue.length > 0}{t('orders.needAttention', { issues: controller.counts.issues, count: controller.orders.length })}{liveAt ? t('orders.livePricesFrom', { time: liveAt }) : ''}{#if partlyChecked}{t('orders.quantitiesSome', { count: controller.measured.count, total: controller.measured.of })}{/if}
      {:else if controller.liveTop.quotes.size > 0}{#if controller.livePricesMissing}{t('orders.livePricesMissing', { count: controller.livePricesMissing })}{:else if controller.pricesUnjudged}{t('orders.unjudged', { count: controller.pricesUnjudged })}{liveAt ? t('orders.livePricesFrom', { time: liveAt }) : ''}{:else}{t('orders.noIssuesLive', { count: controller.orders.length })}{liveAt ? t('orders.at', { time: liveAt }) : ''}{/if}{#if partlyChecked}{t('orders.quantitiesSome', { count: controller.measured.count, total: controller.measured.of })}{/if}
      {:else if partlyChecked && controller.measured.count === 0}{t('orders.nothingFlagged')}{t('orders.quantitiesSome', { count: 0, total: controller.measured.of })}
      {:else if partlyChecked}{t('orders.noIssuesScanSome', { count: controller.measured.count, total: controller.measured.of })}
      {:else if controller.ownedChecked}{t('orders.noIssuesScan', { count: controller.measured.count })}
      {:else}{t('orders.nothingFlagged')}
      {/if}{#if controller.phase === 'done' && controller.liveTop.quotes.size > 0 && controller.livePricesMissing && controller.queue.length > 0}{' · '}{t('orders.livePricesMissing', { count: controller.livePricesMissing })}{/if}{#if controller.uncheckedText} · {controller.uncheckedText}{/if}
    </span>{/if}
    <span class="grow"></span>
    {#if controller.healthSummary.overpriced + controller.healthSummary.underbid > 1}
      <button class="btn fix-all" onclick={controller.fixAllPrices} disabled={unconfirmed} {@attach waiting(() => controller.fixAllBusy)} title={controller.fixAllTitle}>{t('orders.fixAll')}</button>
    {/if}
  </div>
  {#if controller.health.length > 0}
    <div class="bar">
      <span class="chips">
        {#if controller.healthSummary.overpriced}<span class="chip fix">{t('orders.chip.overpriced', { count: controller.healthSummary.overpriced })}</span>{/if}
        {#if controller.healthSummary.underbid}<span class="chip fix">{t('orders.chip.underbid', { count: controller.healthSummary.underbid })}</span>{/if}
        {#if controller.healthSummary.underpriced}<span class="chip fix">{t('orders.chip.underpriced', { count: controller.healthSummary.underpriced })}</span>{/if}
        {#if controller.healthSummary.excessQty}<span class="chip">{t('orders.chip.excess', { count: controller.healthSummary.excessQty })}</span>{/if}
        {#if controller.healthSummary.notOwned}<span class={['chip', { bad: controller.health.some((h) => h.kind === 'not-owned' && !controller.uncertain(h)) }]}>{t('orders.chip.notOwned', { count: controller.healthSummary.notOwned })}</span>{/if}
        {#if controller.healthSummary.keptQty}<span class="chip">{t('orders.chip.kept', { count: controller.healthSummary.keptQty })}</span>{/if}
        {#if controller.healthSummary.overListed}<span class="chip">{t('orders.chip.overListed', { count: controller.healthSummary.overListed })}</span>{/if}
        {#if controller.healthSummary.rankShort}<span class="chip">{t('orders.chip.rankShort', { count: controller.healthSummary.rankShort })}</span>{/if}
      </span>
    </div>
  {/if}
  {#if controller.liveTop.phase === 'error' && controller.liveTop.error}
    <RetryNotice message={t('orders.liveFailed', { error: controller.liveTop.error })} onretry={controller.checkLive} />
  {/if}
  <div class="bar order-filters">
    <span class="ui-segmented" role="group" aria-label={t('orders.show')} {@attach roving()}>
      <button type="button" aria-pressed={controller.show === 'all'} onclick={() => (controller.show = 'all')}>{t('orders.filter.all')} {@render tally(controller.counts.all, controller.counted, 'orders.countUnknown')}</button>
      <button type="button" aria-pressed={controller.show === 'sell'} onclick={() => (controller.show = 'sell')}>{t('orders.filter.sell')} {@render tally(controller.counts.sell, controller.counted, 'orders.countUnknown')}</button>
      <button type="button" aria-pressed={controller.show === 'buy'} onclick={() => (controller.show = 'buy')}>{t('orders.filter.buy')} {@render tally(controller.counts.buy, controller.counted, 'orders.countUnknown')}</button>
      <button type="button" aria-pressed={controller.show === 'hidden'} onclick={() => (controller.show = 'hidden')}>{t('orders.filter.hidden')} {@render tally(controller.counts.hidden, controller.counted, 'orders.countUnknown')}</button>
      <button type="button" class={{ issues: controller.counts.issues > 0 }} aria-pressed={controller.show === 'issues'} onclick={() => (controller.show = 'issues')}>{t('orders.filter.issues')} {@render tally(controller.counts.issues, controller.issuesCounted, 'orders.issuesUnknown')}</button>
    </span>
    <input class="input order-search" {@attach searchShortcut()} type="text" placeholder={t('orders.filterPlaceholder')} aria-label={t('orders.filterLabel')} bind:value={controller.nameFilter} />
    <button
      class="btn ghost bulk-visibility"
      onclick={() => controller.bulkSetVisible(true)}
      disabled={controller.bulkBusy || unconfirmed || controller.orders.every((o) => o.visible == null || o.visible)}
      title={t('orders.allVisibleTitle')}
    >{t('orders.allVisible')}</button>
    <button
      class="btn ghost bulk-visibility"
      onclick={() => controller.bulkSetVisible(false)}
      disabled={controller.bulkBusy || unconfirmed || controller.orders.every((o) => o.visible == null || !o.visible)}
      title={t('orders.allHiddenTitle')}
    >{t('orders.allHidden')}</button>
    <button class="btn" onclick={controller.loadOrders} {@attach waiting(() => controller.phase === 'loading')}>{t('orders.refresh')}</button>
  </div>

  {#if controller.phase === 'error'}
    <RetryNotice message={t(controller.orders.length > 0 ? 'orders.refreshFailed' : 'orders.loadFailed', { error: controller.error ?? '' })} onretry={controller.loadOrders} />
  {/if}
  {#if controller.unreadText && controller.phase !== 'locked'}
    <div class="line" role="status"><span class="exp">{controller.unreadText}</span></div>
  {/if}
  {#if controller.phase === 'locked'}
    <div class="line locked">
      {#if controller.authCode === 'needs_login'}
        <span class="exp">{t('orders.signInToSee')}</span>
        <button type="button" class="btn primary" onclick={() => controller.requestAuth('needs_login')}>{t('orders.signIn')}</button>
      {:else}
        <span class="exp">{t('orders.unlockToSee')}</span>
        <button type="button" class="btn primary" onclick={() => controller.requestAuth('needs_unlock')}>{t('orders.unlock')}</button>
        <button type="button" class="btn" onclick={() => controller.requestAuth('needs_login')}>{t('orders.signInAgain')}</button>
      {/if}
    </div>
  {:else if waitingForFirst}
    <LoadingRows label={t('orders.fetching')} />
  {:else if controller.phase === 'done' && controller.orders.length === 0 && controller.unread.length === 0}
    <div class="line"><span class="exp">{t('orders.none')}</span></div>
  {:else if controller.orders.length > 0}
    <div class="scroll" {@attach fitTable}>
      <!-- Sized by content: numbers and buttons take what they need, Item and
           Health share the rest, so the table fits the panel instead of
           scrolling its last column out of view. -->
      <table class="tw orders-table">
        <thead>
          <tr>
            <th class="l">{t('orders.col.item')}</th>
            <th class="fix"><span class="sr-only">{t('orders.col.fix')}</span></th>
            <th data-drop="1" data-group>{t('orders.col.type')}</th>
            <th>{t('orders.col.qty')}</th>
            <th>{t('orders.col.lot')}</th>
            <th data-group title={t('orders.col.askTitle')}>{t('orders.col.ask')}</th>
            <th data-drop="2" title={t('orders.col.bidTitle')}>{t('orders.col.bid')}</th>
            <th class="l health" data-group data-key>{t('orders.col.health')}</th>
            <th>{t('orders.col.visible')}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each controller.shown as o, index (o.id)}
            {const busy = $derived(controller.busyIds.has(o.id))}
            {const live = $derived(controller.liveTop.quotes.size > 0 ? controller.liveForOrder(o) : null)}
            {const issues = $derived(controller.queue.filter((q) => q.id === o.id))}
            {const confirming = $derived(controller.confirmId === o.id || (controller.healthConfirmId === o.id && issues.length > 0))}
            {const unpriced = $derived(controller.unpriced(o))}
            {const editNote = $derived(controller.editingId === o.id ? controller.editNote : null)}
            <!-- Only a verdict the app can't vouch for is a caution: a quantity it
                 may have miscounted, or a drift read off the snapshot, where the
                 cheapest ask could be the player's own. -->
            {const unsure = $derived(issues.length > 0 && issues.every((q) => q.kind !== 'health' || controller.uncertain(q.h)))}
            <tr data-row={o.id} class={{ busy, confirming }} data-report-item={o.slug || undefined} data-report-name={controller.itemName(o)}>
              <td class={['l', { 'action-edge': issues.length > 0 && !confirming && !unsure, 'caution-edge': unsure && !confirming }]}><span class="item-id">{#if o.slug}<ItemArt slug={o.slug} name={controller.itemName(o)} />{/if}<span>{controller.itemName(o)}{#if controller.itemTier(o)}<span class="muted">{' · '}{controller.itemTier(o)}</span>{/if}</span></span></td>
              <td class="l act fix">
                {#each issues as q (q.key)}
                  {#if q.kind === 'health'}
                    {#if q.h.kind === 'not-owned' && controller.healthConfirmId === q.id}
                      <!-- svelte-ignore a11y_no_static_element_interactions (Escape backs out of the confirmation.) -->
                      <span class="confirm-pair" onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); controller.cancelDelete(q.id); } }}>
                        <button class="btn xs bad" onclick={() => controller.applyFix(q.h)} disabled={unconfirmed} {@attach waiting(() => busy)} title={t('orders.confirmDelete')}>{t('orders.confirm')}</button>
                        <button class="btn xs x" {@attach fromAction(focusIf, () => true)} onclick={() => controller.cancelDelete(q.id)} title={t('orders.cancel')} aria-label={t('orders.cancelDelete')}>×</button>
                      </span>
                    {:else if controller.canFix(q.h)}
                      <button class={['btn xs', { bad: q.h.kind === 'not-owned' }]} {@attach fromAction(focusIf, () => controller.restoreFocusTo === q.id)} onclick={() => controller.armOrFix(q.h)} disabled={unconfirmed} {@attach waiting(() => busy)} title={controller.healthWhy(q.h)}>{controller.healthAction(q.h)}</button>
                    {/if}
                    {const keepRules = $derived(controller.keepRulesFor(q.h))}
                    {#if keepRules}<button class="btn xs ghost" onclick={keepRules} title={controller.healthWhy(q.h)} aria-label={t('orders.keepRulesFor', { item: controller.itemLabel(o) })}>{t('orders.action.keepRules')}</button>{/if}
                  {:else}
                    <!-- A snapshot price is days old: the fix is offered once a live check confirms it. -->
                    <button class="btn xs" onclick={controller.checkLive} {@attach waiting(() => controller.liveTop.phase === 'running')} title={t('orders.checkLiveTitle')}>{t('orders.checkLive')}</button>
                  {/if}
                {/each}
              </td>
              <td><span class={['type', { buy: o.side === 'buy' }]}>{o.side === 'sell' ? t('orders.side.sell') : o.side === 'buy' ? t('orders.side.buy') : o.side ?? '?'}</span></td>
              <td>{o.quantity ?? '?'}</td>
              <td class="price">
                {#if controller.editingId === o.id}
                  <input type="number" {@attach steadyNumber} class="price-input" data-order={o.id} bind:value={controller.editValue} min="1" max={MAX_PLATINUM} aria-label={t('orders.newPrice', { item: controller.itemLabel(o) })} aria-describedby={editNote ? 'order-edit-note' : undefined}
                    {@attach waiting(() => busy)}
                    onkeydown={(event) => {
                      if (event.isComposing) return;
                      if (event.key === 'Enter') { event.preventDefault(); if (!busy && !unconfirmed) void saveEdit(o); }
                      else if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); cancelEdit(o.id); }
                    }} />
                  <button class="btn xs" onclick={() => saveEdit(o)} disabled={unconfirmed} {@attach waiting(() => busy)} aria-label={t('orders.savePrice', { item: controller.itemLabel(o) })}>{t('orders.save')}</button>
                  <button class="btn xs x" onclick={() => cancelEdit(o.id)} title={t('orders.cancel')} aria-label={t('orders.cancelEdit')}>×</button>
                {:else}
                  <span class="fg">{o.platinum}<span class="unit">p</span></span>
                  {#if (o.per_trade ?? 1) > 1}<span class="unit">{t('orders.units', { count: o.per_trade ?? 1 })}</span>{/if}
                  <button class="btn xs ghost edit" data-order={o.id} onclick={() => editPrice(o)} disabled={unconfirmed} {@attach waiting(() => busy)} title={t('orders.editPrice')} aria-label={t('orders.editPriceFor', { item: controller.itemLabel(o) })}>✎</button>
                {/if}
              </td>
              <td>{#if live && !live.error && live.low_sell != null}{Number(live.low_sell.toFixed(2))}<span class="unit">p</span>{:else}<Missing reason={liveMissing(live, 'orders.live.noAsk')} />{/if}</td>
              <td>{#if live && !live.error && live.top_buy != null}{Number(live.top_buy.toFixed(2))}<span class="unit">p</span>{:else}<Missing reason={liveMissing(live, 'orders.live.noBid')} />{/if}</td>
              <td class="l health-cell">
                {#each issues as q (q.key)}
                  {#if q.kind === 'health'}
                    {const may = $derived(controller.uncertain(q.h))}
                    <span class={['issue', { fix: !may && (q.h.kind === 'overpriced' || q.h.kind === 'underbid' || q.h.kind === 'underpriced'), may, bad: q.h.kind === 'not-owned' && !may }]} title={controller.healthWhy(q.h)}>
                      {#if q.h.kind === 'overpriced' || q.h.kind === 'underbid' || q.h.kind === 'underpriced'}
                        <span class="to">{Number(q.h.current.toFixed(2))}p → <b>{Number(q.h.suggested.toFixed(2))}p</b></span>
                        {q.h.kind === 'overpriced' ? controller.overpricedText : q.h.kind === 'underpriced' ? controller.underpricedText : t('orders.health.underbid')}
                        {#if q.h.slowVol != null}<SlowToSell volume={q.h.slowVol} tag />{/if}
                      {:else if q.h.kind === 'excess-qty'}
                        <span class="to">×{q.h.current} → <b>×{q.h.suggested}</b></span>
                        {t(may ? 'orders.health.mayExcess' : 'orders.health.excess')}
                      {:else if q.h.kind === 'kept-qty'}
                        <span class="to">×{q.h.current}{#if q.h.suggested > 0}{' '}→ <b>×{q.h.suggested}</b>{/if}</span>
                        {t(may ? 'orders.health.mayKept' : 'orders.health.kept')}
                      {:else if q.h.kind === 'over-listed'}
                        <span class="to">×{q.h.current}</span>
                        {t(may ? 'orders.health.mayOverListed' : 'orders.health.overListed')}
                      {:else if q.h.kind === 'rank-short'}
                        <span class="to">×{q.h.current} → <b>×{q.h.suggested}</b></span>
                        {t('orders.health.rankShort')}
                      {:else}
                        <span class="to">×{q.h.current}</span>
                        {t(may ? 'orders.health.mayNotOwned' : 'orders.health.notOwned')}
                      {/if}
                    </span>
                  {:else}
                    <span class="issue may" title={controller.driftWhy(q.d)}>
                      <span class="to">{Number(q.d.listed.toFixed(2))}p → <b>{Number(q.d.suggested.toFixed(2))}p</b></span>
                      {controller.driftText(q.d)}
                      {#if q.d.slow_vol != null}<SlowToSell volume={q.d.slow_vol} tag />{/if}
                    </span>
                  {/if}
                {/each}
                <!-- A hint from the snapshot already says its price is not live. -->
                {#if !editNote && !issues.some((q) => q.kind === 'drift') && (unpriced || !issues.length)}<span class="muted">{UNPRICED[unpriced ?? 'judged']()}</span>{/if}
                {#if editNote}<span class="issue" id="order-edit-note">{editNote}</span>{/if}
              </td>
              <td>
                <button
                  class="visbtn {o.visible ? 'on' : 'off'}"
                  onclick={() => controller.toggleVisible(o)}
                  disabled={unconfirmed || o.visible == null}
                  {@attach waiting(() => busy)}
                  title={t(o.visible == null ? 'orders.visUnknownTitle' : o.visible ? 'orders.makeHiddenTitle' : 'orders.makeVisibleTitle')}
                  aria-label={t(o.visible == null ? 'orders.visUnknown' : o.visible ? 'orders.visOn' : 'orders.visOff', { item: controller.itemLabel(o) })}
                ><span class={['vis', { off: !o.visible }]}>{o.visible == null ? '?' : t(o.visible ? 'orders.on' : 'orders.off')}</span></button>
              </td>
              <td class="act">
                {#if controller.confirmId === o.id}
                  <!-- svelte-ignore a11y_no_static_element_interactions (Escape backs out of the confirmation.) -->
                  <span class="confirm-pair" onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); cancelRemove(o.id); } }}>
                    <button class="btn xs bad" onclick={() => confirmRemove(o, index)} disabled={unconfirmed} {@attach waiting(() => busy)} title={t('orders.confirmDelete')} aria-label={t('orders.confirmDeleteItem', { item: controller.itemLabel(o) })}>{t('orders.confirm')}</button>
                    <button class="btn xs x" {@attach fromAction(focusIf, () => true)} onclick={() => cancelRemove(o.id)} title={t('orders.cancel')} aria-label={t('orders.cancelDelete')}>×</button>
                  </span>
                {:else}
                  <button class="btn xs x delete" data-order={o.id} onclick={() => controller.removeOne(o)} disabled={unconfirmed} {@attach waiting(() => busy)} title={t('orders.delete')} aria-label={t('orders.deleteItem', { item: controller.itemLabel(o) })}>✕</button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if controller.shown.length === 0}
      <div class="line"><span class="exp">{t('orders.noMatch')}</span> <button class="btn xs ghost" onclick={() => { controller.show = 'all'; controller.nameFilter = ''; }}>{t('orders.clear')}</button></div>
    {/if}
    {#if controller.queue.some((q) => q.kind === 'drift')}
      <div class="line">
        <span class="exp">{t('orders.snapshotNote', { age: marketStaleness ?? t('orders.unknownTime') })}<button class="linkish" onclick={controller.checkLive} {@attach waiting(() => controller.liveTop.phase === 'running')}>{t('orders.checkLiveLink')}</button>{t('orders.forExact')}</span>
      </div>
    {/if}
  {/if}
</section>

<Toast toasts={controller.toasts} ondismiss={controller.dismissToast} subject={toastSubject} />

<style>
  /* Bars may wrap on a narrow desk (the seg + filter + three buttons). */
  .bar { flex-wrap: wrap; row-gap: var(--s1); padding-top: var(--s1); padding-bottom: var(--s1); }
  .chips { display: inline-flex; gap: var(--s1); }
  /* Open issues are something to act on, so ink and weight; the selected
     inversion still wins. */
  .ui-segmented > .issues:not([aria-pressed="true"]) { color: var(--fg); font-weight: 600; }
  .chip {
    display: inline-flex; align-items: center;
    height: var(--ctl-xs);
    padding: 0 var(--s2);
    font-size: var(--text-caption); color: var(--muted);
    border: 1px solid var(--border); border-radius: var(--radius-tag);
  }
  .chip.fix { color: var(--fg); border-color: var(--fg); }
  .chip.bad { color: var(--bad); border-color: var(--bad); }
  /* Item and Health split the slack; Health wraps rather than widening the
     table. The minimums leave room for a classic 15px scrollbar (Windows) at
     1200px with Delete's Confirm open. */
  .orders table.tw th.l { width: 55%; min-width: 8rem; }
  .orders table.tw th.health { width: 45%; min-width: 10rem; }
  /* Beats the shared td.l wrapping, which stacked the fix buttons over the item. */
  .orders table.tw td.fix { white-space: nowrap; overflow-wrap: normal; text-align: left; }
  td.fix .btn + .btn { margin-left: var(--s1); }
  .orders table.tw td.act { white-space: nowrap; }
  td.health-cell { font-family: var(--font-body); font-size: var(--text-caption); white-space: normal; color: var(--muted); }
  td.health-cell .issue { display: block; }
  td.health-cell .issue.fix { color: var(--fg); }
  td.health-cell .issue.may { padding-left: var(--s1); border-left: 2px dashed var(--warn); }
  td.health-cell .issue.bad { color: var(--bad); }
  td.health-cell .to { font-family: var(--font-mono); color: var(--muted); margin-right: var(--s1); }
  td.health-cell .to b { color: var(--fg); font-weight: 600; }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  /* Price cell: number + a quiet ✎; the inline editor swaps in at 24px. */
  td.price { overflow: visible; }
  td.price .edit { margin-left: var(--s1); color: var(--muted); border-color: transparent; }
  td.price .edit:hover:not(:disabled) { color: var(--fg); border-color: var(--border); }
  td.price input[type="number"] {
    font: inherit; font-family: var(--font-mono); font-size: var(--text-caption);
    height: var(--ctl-xs); width: 4.5rem; padding: 0 var(--s1);
    background: var(--panel-2); color: var(--fg);
    border: 1px solid var(--border); border-radius: var(--radius-input);
    vertical-align: middle;
  }
  /* Visible toggle: a bare button around the ON/OFF pill. */
  .visbtn { appearance: none; background: transparent; border: none; padding: 0; height: var(--ctl-xs); cursor: pointer; }
  .visbtn:hover:not(:disabled) { background: transparent; }
  .visbtn:hover:not(:disabled) .vis { background: var(--ink-bar); border-color: var(--ink-bar); color: var(--on-ink); }
  button.linkish { background: none; border: 0; padding: 0; color: var(--fg); text-decoration: underline; cursor: pointer; font: inherit; }
  button.linkish:hover:not(:disabled) { text-decoration-thickness: 2px; }
  .order-filters { gap: var(--s2) var(--s3); padding-block: var(--s2); }
  .order-search { flex: 0 1 15rem; min-width: 10rem; }
  .orders td:last-child .btn { white-space: nowrap; }
</style>
