<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { createOrdersController, type OrdersInput } from '../orders/controller.svelte';
  import { useDesktopServices } from '../shell/desktop-context';

  let { input, active, wfmStatus, onconnect }: {
    input: Omit<OrdersInput, 'active'>;
    active: boolean;
    wfmStatus: { logged_in: boolean; unlocked: boolean } | null;
    onconnect: () => void;
  } = $props();
  // Getters, so the controller follows the live props rather than a copy.
  const controller = untrack(() => createOrdersController({
    get transport() { return input.transport; },
    get market() { return input.market; },
    get sessionEpoch() { return input.sessionEpoch; },
    get onauthrequired() { return input.onauthrequired; },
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
  {#if !connected && controller.phase !== 'done'}
    <div class="gm-empty"><p>{t('gaming.ordersLocked')}</p><button type="button" class="gm-action primary" data-pad-default onclick={onconnect}>{t('gaming.connect')}</button></div>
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
        {@const listed = controller.orderById(issue.id)}
        {@const tier = listed ? controller.itemTier(listed) : ''}
        <li>
          {#if controller.canFix(issue)}
            <button type="button" class="gm-row issue" data-pad-default={index === padDefault ? '' : undefined} disabled={controller.busyIds.has(issue.id)} onclick={() => { if (controller.healthConfirmId === issue.id) { controller.healthConfirmId = null; void controller.applyFix(issue); } else controller.armOrFix(issue); }}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
              </span>
              <span class="gm-verb">{controller.healthConfirmId === issue.id ? t('orders.confirm') : controller.healthAction(issue)}</span>
            </button>
          {:else if controller.keepRulesFor(issue)}
            <!-- Nothing to lower to: keeping fewer is the fix the pad can reach. -->
            <button type="button" class="gm-row issue" data-pad-default={index === padDefault ? '' : undefined} onclick={() => controller.keepRulesFor(issue)?.()}>
              <span class="gm-main">
                <span class="gm-name">{issue.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
                <span class="gm-sub">{controller.healthWhy(issue)}</span>
              </span>
              <span class="gm-verb">{t('orders.action.keepRules')}</span>
            </button>
          {:else}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex (Nothing to press: the reason says what the player can do, and the row still takes focus so the cursor shows where they are, as a Ledger row does.) -->
            <div class="gm-row issue static" tabindex="0" data-pad-default={index === padDefault ? '' : undefined}>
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
