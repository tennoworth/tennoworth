<script lang="ts">
  import { tick, untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import type { OrdersController } from '../orders/controller.svelte';
  import type { HiddenListings } from '../orders/hidden-listings.svelte';
  import type { OwnOrder } from '../../contracts/generated/desktop';
  import { busy } from '../../ui/keyboard-actions';
  import { focusNextStep } from './navigator';

  let { controller, active, hidden, hiddenOnly = false, onshowall, wfmStatus, unlocking = false, onconnect, onsignin }: {
    controller: OrdersController;
    active: boolean;
    hidden?: HiddenListings;
    /** Only the listings Sell's line counts, each with Show: Sell opens the
     *  section so when it cannot name them all. Those kept hidden, or the scan
     *  proves wrong, are not for a run of Show presses. */
    hiddenOnly?: boolean;
    onshowall?: () => void;
    /** The quiet attempt is running: Unlock joins it, Sign in again waits. */
    unlocking?: boolean;
    wfmStatus: { logged_in: boolean; unlocked: boolean } | null;
    onconnect: () => void;
    onsignin: () => void;
  } = $props();
  // The shell's onauthrequired tries the saved sign-in without a dialog,
  // which would hold the pad on a section it is only stepping through; when
  // that fails the section offers Unlock and Sign in again itself.

  // Fixes need live prices; read them once per load rather than on request,
  // because a pad has no spare button for it.
  let checkedFor = 0;
  $effect(() => {
    const load = controller.viewLoads;
    if (controller.phase !== 'done' || !controller.orders.length || !active) return;
    untrack(() => {
      if (checkedFor === load) return;
      checkedFor = load;
      void checkPrices();
    });
  });

  // Only what one press fixes counts as needing a fix; advice is to check.
  const pressFixes = (issue: (typeof controller.health)[number]) => !controller.uncertain(issue) && (controller.canFix(issue) || !!controller.keepRulesFor(issue));
  let fixable = $derived(new Set(controller.health.filter(pressFixes).map((issue) => issue.id)).size);
  let issueIds = $derived(new Set(controller.health.map((issue) => issue.id)));
  // The pad starts on the first fix it can apply, so A does something.
  let padDefault = $derived(Math.max(0, controller.health.findIndex(pressFixes)));
  let others = $derived(controller.orders.filter((o) => o.side !== 'buy' && !issueIds.has(o.id)));
  let listedBefore = new Set<string>();
  let unseen = $derived.by(() => {
    if (!hiddenOnly) { listedBefore = new Set(); return []; }
    const waiting = new Set(hidden?.waiting.map((o) => o.id));
    // One listed here stays while it is checked again, or a refresh failed.
    const stays = (o: OwnOrder) => listedBefore.has(o.id) && o.visible === false && (controller.phase === 'error' || controller.judged(o) === 'pending');
    const rows = controller.orders.filter((o) => waiting.has(o.id) || stays(o));
    listedBefore = new Set(rows.map((o) => o.id));
    return rows;
  });
  // A read that takes the row under the cursor away must not leave the cursor
  // on the next listing's Show; a row the player showed moves on to it.
  const showing = new Set<string>();
  async function toggle(order: OwnOrder) {
    showing.add(order.id);
    await controller.toggleVisible(order);
    await tick();
    showing.delete(order.id);
  }
  let section = $state<HTMLElement>();
  $effect.pre(() => {
    const ids = new Set(unseen.map((o) => o.id));
    const row = hiddenOnly && untrack(() => section)?.querySelector<HTMLElement>('[data-order]:focus');
    const id = row && row.dataset.order;
    if (id && !ids.has(id) && !showing.has(id)) void tick().then(() => section?.querySelector<HTMLElement>('[data-show-all]')?.focus());
  });
  let priceFixes = $derived(controller.healthSummary.overpriced + controller.healthSummary.underbid > 0);
  let connected = $derived(!!wfmStatus?.unlocked);

  // A price is only known to be right once a live check has answered for it.
  let checking = $derived(controller.liveTop.phase === 'running');
  let checked = $derived(controller.liveTop.phase === 'done');
  let verdict = $derived(fixable ? t('gaming.ordersIssues', { count: fixable })
    : controller.counts.issues ? t('gaming.ordersToCheck', { count: controller.counts.issues })
    : !controller.counts.sell || controller.livePricesMissing ? ''
    : controller.pricesUnjudged ? t('orders.unjudged', { count: controller.pricesUnjudged })
    : checked ? t('gaming.ordersFine') : '');
  let liveProblem = $derived(controller.liveTop.phase === 'error' ? t('orders.liveFailed', { error: controller.liveTop.error ?? '' })
    : checked && controller.livePricesMissing ? t('orders.livePricesMissing', { count: controller.livePricesMissing }) : null);
  let retrying = $state<string | null>(null);
  let liveNotice = $derived(checking ? retrying : liveProblem);
  async function checkPrices() {
    const failed = liveProblem;
    if (!checking) retrying = failed;
    await controller.checkLive();
    await tick();
    if (failed && document.activeElement === document.body) focusNextStep(document.body);
  }
  export function secondary() { if (!hiddenOnly && priceFixes && !controller.fixAllBusy) void controller.fixAllPrices(); }
</script>

<section class="gm-section" aria-labelledby="gm-orders-title" bind:this={section}>
  <header class="gm-head">
    <h2 id="gm-orders-title">{t('gaming.orders')}</h2>
    {#if controller.phase === 'done'}
      <p class="muted" role="status">{unseen.length ? t('sell.hiddenFromBuyers', { count: unseen.length }) : t('gaming.ordersCount', { count: controller.orders.length })}{#if verdict}{' · '}{verdict}{/if}{#if checking}{' · '}{t('gaming.ordersChecking')}{/if}{#if controller.uncheckedText}{' · '}{controller.uncheckedText}{/if}{#if hiddenOnly && priceFixes}{' · '}{t('gaming.fixAllAfterShowAll')}{/if}</p>
      {#if hiddenOnly}{#if unseen.length}{@render showAll()}{/if}
      {:else if priceFixes}<button type="button" class="gm-action" disabled={controller.fixAllBusy} onclick={secondary}><kbd class="gm-key">X</kbd>{t('gaming.fixAll')}</button>{/if}
    {/if}
  </header>
  {#if (!connected && controller.phase !== 'done') || controller.phase === 'locked'}
    {const locked = $derived(controller.phase === 'locked' ? controller.authCode === 'needs_unlock' && wfmStatus?.logged_in !== false : !!wfmStatus?.logged_in)}
    <div class="gm-empty"><p>{t(locked ? 'gaming.ordersLocked' : 'gaming.ordersSignedOut')}</p><button type="button" class="gm-action primary" data-pad-default aria-busy={locked && unlocking} onclick={onconnect}>{t(locked && unlocking ? 'auth.unlocking' : locked ? 'gaming.unlock' : 'gaming.signIn')}</button>{#if locked}<button type="button" class="gm-action" {@attach busy(() => unlocking)} onclick={onsignin}>{t('gaming.signInAgain')}</button>{/if}</div>
  {:else if (controller.phase === 'loading' || controller.phase === 'idle') && !controller.orders.length}
    <div class="gm-empty"><p>{t('gaming.loadingOrders')}</p></div>
  {:else if controller.phase === 'error' && !controller.orders.length}
    {@render failed(t('orders.loadFailed', { error: controller.error ?? '' }))}
  {:else if controller.phase === 'done' && !controller.orders.length}
    <div class="gm-empty"><p>{controller.unreadText ?? t('gaming.noOrders')}</p></div>
  {:else}
    <!-- A failed refresh keeps the orders already loaded and says so above them. -->
    {#if controller.phase === 'error'}{@render failed(t('orders.refreshFailed', { error: controller.error ?? '' }))}{/if}
    {#if controller.phase === 'done' && liveNotice}
      <div class="gm-notice" data-tone="bad" role="alert">
        <p>{liveNotice}</p>
        <button type="button" class="gm-action" data-pad-retry {@attach busy(() => checking)} onclick={checkPrices}>{checking ? t('orders.checkingLive', controller.liveTop.progress) : t('ui.retry')}</button>
      </div>
    {/if}
    {#if controller.unreadText}<p class="muted" role="status">{controller.unreadText}</p>{/if}
    {#if hiddenOnly && !unseen.length}
      <div class="gm-empty"><p>{t('gaming.noneHidden')}</p>{@render showAll()}</div>
    {:else}
    <ul class="gm-list" data-pad-scroll>
      {#if hiddenOnly}
        {#each unseen as order, index (order.id)}{@render listing(order, index === 0)}{/each}
      {:else}
      {#each controller.health as issue, index (`${issue.id}:${issue.kind}`)}
        {const listed = $derived(controller.orderById(issue.id))}
        {const tier = $derived(listed ? controller.itemTier(listed) : '')}
        <li>
          {#if controller.canFix(issue)}
            <button type="button" class={['gm-row issue', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} data-pad-default={index === padDefault ? '' : undefined} disabled={controller.busyIds.has(issue.id)} onclick={() => { if (controller.healthConfirmId === issue.id) { controller.healthConfirmId = null; void controller.applyFix(issue); } else controller.armOrFix(issue); }}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
                {#if listed}{@render noPrice(listed)}{/if}
              </span>
              <span class="gm-verb">{controller.healthConfirmId === issue.id ? t('orders.confirm') : controller.healthAction(issue)}</span>
            </button>
          {:else if controller.keepRulesFor(issue)}
            <!-- Nothing to lower to: keeping fewer is the fix the pad can reach. -->
            <button type="button" class={['gm-row issue', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} data-pad-default={index === padDefault ? '' : undefined} onclick={() => controller.keepRulesFor(issue)?.()}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
                {#if listed}{@render noPrice(listed)}{/if}
              </span>
              <span class="gm-verb">{t('orders.action.keepRules')}</span>
            </button>
          {:else}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Nothing to press: the reason says what the player can do, and the row still takes focus so the cursor shows where they are, as a Ledger row does.) -->
            <div class={['gm-row issue static', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} tabindex="0" data-pad-default={index === padDefault ? '' : undefined}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
                {#if listed}{@render noPrice(listed)}{/if}
              </span>
            </div>
          {/if}
        </li>
      {/each}
      {#each others as order (order.id)}{@render listing(order, false)}{/each}
      {/if}
    </ul>
    {/if}
  {/if}
</section>

{#snippet failed(message: string)}
  <div class="gm-notice" data-tone="bad" role="alert">
    <p>{message}</p>
    <button type="button" class="gm-action" data-pad-default onclick={controller.loadOrders}>{t('ui.retry')}</button>
  </div>
{/snippet}

{#snippet showAll()}<button type="button" class="gm-action" data-show-all data-pad-default={unseen.length ? undefined : ''} onclick={onshowall}>{t('gaming.showAllOrders')}</button>{/snippet}

{#snippet noPrice(order: OwnOrder)}{const why = $derived(controller.unpriced(order))}{#if why}<span class="gm-sub">{t(why === 'unread' ? 'orders.rowUnread' : 'orders.rowUnjudged')}</span>{/if}{/snippet}

{#snippet listing(order: OwnOrder, first: boolean)}
  <li>
    <button type="button" class="gm-row" data-order={order.id} data-pad-default={first ? '' : undefined} disabled={controller.busyIds.has(order.id)} onclick={() => void toggle(order)}>
      <span class="gm-main">
        <span class="gm-name">{controller.itemName(order)}{#if controller.itemTier(order)}<span class="gm-sub">{' · '}{controller.itemTier(order)}</span>{/if}</span>
        <span class="gm-sub mono">{t('gaming.priceQty', { price: order.platinum, quantity: order.quantity })}{#if order.visible === false}{' · '}{t('gaming.hidden')}{/if}</span>
        {#each controller.health.filter((issue) => issue.id === order.id) as issue (issue.kind)}<span class="gm-sub">{controller.healthWhy(issue)}</span>{/each}
        {@render noPrice(order)}
      </span>
      <span class="gm-verb">{order.visible === false ? t('gaming.show') : t('gaming.hide')}</span>
    </button>
  </li>
{/snippet}
