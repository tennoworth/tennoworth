<script lang="ts">
  import { onDestroy, untrack, type Component } from 'svelte';
  import { createOrdersController, type OrdersInput } from '../../desktop/orders/controller.svelte';
  import { useDesktopServices } from '../../desktop/shell/desktop-context';

  // An orders view over a controller of its own, as the shell gives it one.
  let { view: View, input, active = true, ...rest }: {
    view: Component<any>;
    input: Omit<OrdersInput, 'active'>;
    active?: boolean;
    [prop: string]: unknown;
  } = $props();
  const controller = untrack(() => createOrdersController({
    get transport() { return input.transport; },
    get market() { return input.market; },
    get sessionEpoch() { return input.sessionEpoch; },
    get accountEpoch() { return input.accountEpoch; },
    get onauthrequired() { return input.onauthrequired; },
    get onsummary() { return input.onsummary; },
    get healthPrefs() { return input.healthPrefs; },
    get onchanged() { return input.onchanged; },
    get onkeeprules() { return input.onkeeprules; },
    get active() { return active; },
  }, useDesktopServices()));
  onDestroy(() => controller.dispose());
</script>

<View {controller} {active} {...rest} />
