<script lang="ts">
  // The production listing review over fictional rows, one in each price
  // state: fine, cautions (far from the 48-hour average, well under the
  // cheapest seller), above the lowest of many near-equal sellers, and refusals the send would meet (a quantity past what
  // the row may list, a rank past the top),
  // and a row the Advice column says to wait on, which starts unticked.
  import { setContext } from 'svelte';
  import ListingReviewModal from '../../desktop/selling/ListingReviewModal.svelte';
  import { DESKTOP_CONTEXT, type DesktopServices } from '../../contracts/services';
  import type { DesktopCapabilities } from '../../contracts/desktop';
  import type { ListingCandidate } from '../../contracts/listing';

  let { open = $bindable(false) }: { open?: boolean } = $props();
  setContext(DESKTOP_CONTEXT, {
    desktopAccessStatus: async () => null,
    desktopLiveTopPrices: async () => [],
    desktopTradeSessionState: async () => { throw new Error('No trade session in this sample.'); },
    listenForTauriEvent: () => () => {},
  } as unknown as DesktopServices);
  const transport = {
    submitPlan: async () => ({ plan_id: 'sample', results: [] }),
    bulkVisibility: async () => ({ results: [] }),
  } as unknown as DesktopCapabilities;
  const rows: ListingCandidate[] = [
    { slug: 'primed_flow', name: 'Primed Flow', owned: 2, sellable: 2, low_sell: 23, avg_price: 24, clearing_price: 23 },
    { slug: 'sample_caution', name: 'Sample item far from its average', owned: 1, sellable: 1, low_sell: 40, avg_price: 25, clearing_price: 40 },
    { slug: 'sample_under', name: 'Sample item well under its cheapest seller', owned: 1, sellable: 1, low_sell: 50, avg_price: 20, clearing_price: 30 },
    { slug: 'sample_crowd', name: 'Sample set many sellers ask the same for', owned: 1, sellable: 1, low_sell: 59, avg_price: 60, clearing_price: 60, market: { avg: 60, vol: 265, low_sell: 59, low5_avg: 59.8, low20_avg: 62.2, sells: 72, median_now: 60, median_90d: 60 } },
    { slug: 'sample_sold', name: 'Sample item with no copy left to list', owned: 1, sellable: 0, low_sell: 30, avg_price: 30, clearing_price: 30 },
    { slug: 'sample_rank', name: 'Sample mod past its top rank', owned: 1, sellable: 1, rank: 6, low_sell: 20, avg_price: 20, clearing_price: 20, market: { avg: 20, vol: 4, max_rank: 5 } },
    { slug: 'sample_hold', name: 'Sample prime part the advice says to wait on', owned: 1, sellable: 1, low_sell: 30, avg_price: 30, clearing_price: 30, row_advice: { act: 'wait', basis: 'calendar', overruled: false } },
  ] as ListingCandidate[];
</script>

<ListingReviewModal bind:open {rows} {transport} />
