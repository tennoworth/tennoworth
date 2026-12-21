<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { createOrdersController, type OrdersInput } from '../orders/controller.svelte';
  import { useDesktopServices } from '../shell/desktop-context';
  import { busy } from '../../ui/keyboard-actions';

  let { input, active, wfmStatus, unlocking = false, onconnect, onsignin }: {
    input: Omit<OrdersInput, 'active'>;
    active: boolean;
    /** The quiet attempt is running: Unlock joins it, Sign in again waits. */
    unlocking?: boolean;
    wfmStatus: { logged_in: boolean; unlocked: boolean } | null;
    onconnect: () => void;
    onsignin: () => void;
  } = $props();
  // Getters, so the controller follows the live props rather than a copy.
  // The shell's onauthrequired tries the saved sign-in without a dialog,
  // which would hold the pad on a section it is only stepping through; when
  // that fails the section offers Unlock and Sign in again itself.
  const controller = untrack(() => createOrdersController({
    get transport() { return input.transport; },
    get onauthrequired() { return input.onauthrequired; },
    get asked() { return input.asked; },
    get market() { return input.market; },
    get sessionEpoch() { return input.sessionEpoch; },
    get onsummary() { return input.onsummary; },
    get healthPrefs() { return input.healthPrefs; },
    get onchanged() { return input.onchanged; },
    get onkeeprules() { return input.onkeeprules; },
    get active() { return active; },
  }, useDesktopServices()));

  // Fixes need live prices; read them once per load rather than on request,
  // because a pad has no spare button for it.
  let checkedFor: unknown = null;
  $effect(() => {
    const orders = controller.orders;
    if (controller.phase !== 'done' || !orders.length || !active) return;
    untrack(() => {
      if (checkedFor === orders) return;
      checkedFor = orders;
      void controller.checkLive();
    });
  });

  // Only what one press fixes counts as needing a fix; advice is to check.
  let fixable = $derived(controller.health.filter((issue) => controller.canFix(issue) || !!controller.keepRulesFor(issue)).length);
  let issueIds = $derived(new Set(controller.health.map((issue) => issue.id)));
  // The pad starts on the first fix it can apply, so A does something.
  let padDefault = $derived(Math.max(0, controller.health.findIndex((issue) => controller.canFix(issue) || !!controller.keepRulesFor(issue))));
  let others = $derived(controller.orders.filter((o) => o.side !== 'buy' && !issueIds.has(o.id)));
  let connected = $derived(!!wfmStatus?.unlocked);
  export function secondary() { if (controller.healthSummary.overpriced + controller.healthSummary.underbid > 0 && !controller.fixAllBusy) void controller.fixAllPrices(); }
</script>

<section class="gm-section" aria-labelledby="gm-orders-title">
  <header class="gm-head">
    <h2 id="gm-orders-title">{t('gaming.orders')}</h2>
    {#if controller.phase === 'done'}
      <p class="muted" role="status">{t('gaming.ordersCount', { count: controller.orders.length })} · {fixable ? t('gaming.ordersIssues', { count: fixable }) : controller.health.length ? t('gaming.ordersToCheck', { count: controller.health.length }) : t('gaming.ordersFine')}{#if controller.uncheckedText} · {controller.uncheckedText}{/if}</p>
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
    <div class="gm-empty"><p>{t('gaming.noOrders')}</p></div>
  {:else}
    <!-- A failed refresh keeps the orders already loaded and says so above them. -->
    {#if controller.phase === 'error'}{@render failed(t('orders.refreshFailed', { error: controller.error ?? '' }))}{/if}
    <ul class="gm-list" data-pad-scroll>
      {#each controller.health as issue, index (`${issue.id}:${issue.kind}`)}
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
      {#each others as order (order.id)}
        <li>
          <button type="button" class="gm-row" disabled={controller.busyIds.has(order.id)} onclick={() => void controller.toggleVisible(order)}>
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
