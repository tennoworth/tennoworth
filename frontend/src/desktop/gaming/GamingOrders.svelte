<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import type { OrdersController } from '../orders/controller.svelte';
  import { busy } from '../../ui/keyboard-actions';

  let { controller, active, wfmStatus, unlocking = false, onconnect, onsignin }: {
    controller: OrdersController;
    active: boolean;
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
      void controller.checkLive();
    });
  });

  // Only the listings buyers cannot see, while there are any: Sell opens the
  // section so when it cannot name them all.
  let hiddenCount = $derived(controller.orders.filter((o) => o.side !== 'buy' && o.visible === false).length);
  let filtered = $derived(controller.show === 'hidden' && hiddenCount > 0);
  export function onlyHidden() { return filtered; }
  let issues = $derived(controller.health.filter((issue) => !filtered || controller.orderById(issue.id)?.visible === false));
  // Only what one press fixes counts as needing a fix; advice is to check.
  let fixable = $derived(new Set(issues.filter((issue) => controller.canFix(issue) || !!controller.keepRulesFor(issue)).map((issue) => issue.id)).size);
  let issueIds = $derived(new Set(controller.health.map((issue) => issue.id)));
  // The pad starts on the first fix it can apply, so A does something.
  let padDefault = $derived(Math.max(0, issues.findIndex((issue) => controller.canFix(issue) || !!controller.keepRulesFor(issue))));
  let others = $derived(controller.orders.filter((o) => o.side !== 'buy' && !issueIds.has(o.id) && (!filtered || o.visible === false)));
  let connected = $derived(!!wfmStatus?.unlocked);
  export function secondary() { if (!filtered && controller.healthSummary.overpriced + controller.healthSummary.underbid > 0 && !controller.fixAllBusy) void controller.fixAllPrices(); }
</script>

<section class="gm-section" aria-labelledby="gm-orders-title">
  <header class="gm-head">
    <h2 id="gm-orders-title">{t('gaming.orders')}</h2>
    {#if filtered}
      <p class="muted" role="status">{t('sell.hiddenFromBuyers', { count: hiddenCount })}</p>
      <button type="button" class="gm-action" onclick={() => (controller.show = 'all')}>{t('gaming.showAllOrders')}</button>
    {:else if controller.phase === 'done'}
      <p class="muted" role="status">{t('gaming.ordersCount', { count: controller.orders.length })} · {fixable ? t('gaming.ordersIssues', { count: fixable }) : controller.counts.issues ? t('gaming.ordersToCheck', { count: controller.counts.issues }) : t('gaming.ordersFine')}{#if controller.uncheckedText} · {controller.uncheckedText}{/if}</p>
      {#if controller.healthSummary.overpriced + controller.healthSummary.underbid > 0}<button type="button" class="gm-action" disabled={controller.fixAllBusy} onclick={secondary}><kbd class="gm-key">X</kbd>{t('gaming.fixAll')}</button>{/if}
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
    {#if controller.unreadText}<p class="muted" role="status">{controller.unreadText}</p>{/if}
    <ul class="gm-list" data-pad-scroll>
      {#each issues as issue, index (`${issue.id}:${issue.kind}`)}
        {const listed = $derived(controller.orderById(issue.id))}
        {const tier = $derived(listed ? controller.itemTier(listed) : '')}
        <li>
          {#if controller.canFix(issue)}
            <button type="button" class={['gm-row issue', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} data-pad-default={index === padDefault ? '' : undefined} disabled={controller.busyIds.has(issue.id)} onclick={() => { if (controller.healthConfirmId === issue.id) { controller.healthConfirmId = null; void controller.applyFix(issue); } else controller.armOrFix(issue); }}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
              </span>
              <span class="gm-verb">{controller.healthConfirmId === issue.id ? t('orders.confirm') : controller.healthAction(issue)}</span>
            </button>
          {:else if controller.keepRulesFor(issue)}
            <!-- Nothing to lower to: keeping fewer is the fix the pad can reach. -->
            <button type="button" class={['gm-row issue', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} data-pad-default={index === padDefault ? '' : undefined} onclick={() => controller.keepRulesFor(issue)?.()}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
              </span>
              <span class="gm-verb">{t('orders.action.keepRules')}</span>
            </button>
          {:else}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Nothing to press: the reason says what the player can do, and the row still takes focus so the cursor shows where they are, as a Ledger row does.) -->
            <div class={['gm-row issue static', { 'action-edge': !controller.uncertain(issue), 'caution-edge': controller.uncertain(issue) }]} tabindex="0" data-pad-default={index === padDefault ? '' : undefined}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
              </span>
            </div>
          {/if}
        </li>
      {/each}
      {#each others as order, index (order.id)}
        <li>
          <button type="button" class="gm-row" data-pad-default={filtered && !issues.length && index === 0 ? '' : undefined} disabled={controller.busyIds.has(order.id)} onclick={() => void controller.toggleVisible(order)}>
            <span class="gm-main">
              <span class="gm-name">{controller.itemName(order)}{#if controller.itemTier(order)}<span class="gm-sub">{' · '}{controller.itemTier(order)}</span>{/if}</span>
              <span class="gm-sub mono">{t('gaming.priceQty', { price: order.platinum, quantity: order.quantity })}{#if order.visible === false}{' · '}{t('gaming.hidden')}{/if}</span>
            </span>
            <span class="gm-verb">{order.visible === false ? t('gaming.show') : t('gaming.hide')}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>

{#snippet failed(message: string)}
  <div class="gm-notice" data-tone="bad" role="alert">
    <p>{message}</p>
    <button type="button" class="gm-action" data-pad-default onclick={controller.loadOrders}>{t('ui.retry')}</button>
  </div>
{/snippet}
