<script lang="ts" module>
  export type Extra = 'meta-drift' | 'dispositions' | 'calendar' | 'community-usage';
  export const isExtra = (id: string): id is Extra => id in LABELS;
  const LABELS: Record<Extra, string> = { 'meta-drift': 'Meta drift', dispositions: 'Riven dispositions', calendar: 'Full calendar', 'community-usage': 'Community usage' };
</script>

<script lang="ts">
  import type { AnnouncementFeed } from '../../contracts/generated/desktop';
  import type { Market } from '../../contracts/data';
  import type { SettingsStore } from '../../contracts/state-store';
  import { dispositionChanges } from '../../domain/market-browse';
  import { buildMetaDrift } from '../../domain/meta-drift';
  import CalendarView from '../../features/calendar/CalendarView.svelte';
  import DispositionsPanel from '../../features/market/DispositionsPanel.svelte';
  import MetaDriftPanel from '../../features/market/MetaDriftPanel.svelte';
  import UsageChart from '../showcase/UsageChart.svelte';

  let { market, now, store, loadAnnouncements, open = $bindable(null) }: {
    market: Market | null;
    now: number;
    store?: SettingsStore;
    loadAnnouncements: () => Promise<AnnouncementFeed | null>;
    open?: Extra | null;
  } = $props();
  const offered = $derived((Object.keys(LABELS) as Extra[]).filter(id =>
    id === 'meta-drift' ? buildMetaDrift(market) : id === 'dispositions' ? dispositionChanges(market, 1).length : id === 'calendar' ? market : true));
</script>

<section class="extras" aria-labelledby="more-title">
  <div class="row">
    <h2 id="more-title">More market data</h2>
    {#each offered as id (id)}
      <button type="button" aria-expanded={open === id} aria-controls="extra-panel" onclick={() => (open = open === id ? null : id)}>{LABELS[id]}</button>
    {/each}
  </div>
  <div id="extra-panel" hidden={!open}>
    {#if open === 'community-usage'}<UsageChart />
    {:else if market && open === 'meta-drift'}<div id="meta-drift"><MetaDriftPanel {market} limit={10} embedded /></div>
    {:else if market && open === 'dispositions'}<div id="dispositions"><DispositionsPanel {market} /></div>
    {:else if market && open === 'calendar'}
      <div id="calendar"><CalendarView {market} {now} {loadAnnouncements} {store} surface="hosted" /></div>
    {/if}
  </div>
</section>

<style>
  .extras { display: flex; flex-direction: column; gap: var(--stack); min-width: 0; }
  #extra-panel, #extra-panel > div { min-width: 0; scroll-margin-top: var(--s3); }
  .row { display: flex; flex-wrap: wrap; align-items: stretch; border: 1px solid var(--border); background: var(--panel); }
  h2 { display: flex; align-items: center; margin: 0; padding: 0 var(--inset); font: 600 var(--text-control)/1.4 var(--font-ui); letter-spacing: 0.1em; text-transform: uppercase; color: var(--muted); }
  button { min-height: 2.5rem; padding: 0 var(--inset); border: 0; border-left: 1px solid var(--hairline); background: transparent; color: var(--fg); font: 500 var(--text-control)/1 var(--font-ui); cursor: pointer; }
  button::after { content: ' ▾'; color: var(--muted); }
  button[aria-expanded='true']::after { content: ' ▴'; color: inherit; }
  button:hover { background: var(--hover); }
  button[aria-expanded='true'] { background: var(--ink-bar); color: var(--on-ink); }
  button:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }
  @media (max-width: 48rem) {
    .row { display: grid; }
    h2 { min-height: 2.25rem; }
    button { min-height: 2.75rem; border-left: 0; border-top: 1px solid var(--hairline); text-align: left; }
  }
</style>
