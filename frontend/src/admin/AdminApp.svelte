<script lang="ts">
  import { onMount } from 'svelte';
  import Dashboard from './Dashboard.svelte';
  import StatusPage from './StatusPage.svelte';
  import type { BoxApi, Publisher } from './api';
  import type { ThemeController } from '../ui/theme';

  let { publisher, boxApi, theme }: { publisher: Publisher; boxApi: BoxApi; theme: ThemeController } = $props();
  type Page = 'status' | 'announcements';
  function fromHash(): Page { return location.hash === '#announcements' ? 'announcements' : 'status'; }
  let page = $state<Page>(fromHash());
  onMount(() => {
    const sync = () => { page = fromHash(); };
    window.addEventListener('hashchange', sync);
    return () => window.removeEventListener('hashchange', sync);
  });
</script>

<div class="admin-dashboard">
<nav class="admin-nav" aria-label="Dashboard pages">
  <span class="brand">TennoWorth admin</span>
  <div class="ui-segmented">
    <a href="#status" aria-current={page === 'status' ? 'page' : undefined}>Status</a>
    <a href="#announcements" aria-current={page === 'announcements' ? 'page' : undefined}>Announcements</a>
  </div>
</nav>
<!-- Both pages stay mounted, so a draft in progress survives a look at the box. -->
<main class="admin-status" hidden={page !== 'status'}><StatusPage api={boxApi} active={page === 'status'} /></main>
<div hidden={page !== 'announcements'}><Dashboard {publisher} {theme} /></div>
</div>

<style>
  .admin-nav { width: min(100%, 76rem); margin: 0 auto; padding: var(--s4) var(--s4) 0; display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2) var(--s4); }
  .brand { font: 600 var(--text-section)/1 var(--font-ui); letter-spacing: .04em; }
  .admin-nav .ui-segmented > a[aria-current="page"] { background: var(--ink-bar); color: var(--on-ink); font-weight: 600; }
  .admin-status { width: min(100%, 76rem); margin: 0 auto; padding: var(--s4); }
  :global(.admin-dashboard .ui-panel > header) { margin: calc(-1 * var(--s3)) calc(-1 * var(--inset)) 0; padding: var(--s3) var(--inset); background: var(--rail-bg); color: var(--rail-fg); border-bottom: 2px solid var(--rail-edge); }
  :global(.admin-dashboard .ui-panel > header span) { color: var(--rail-muted); }
  :global(.admin-dashboard .ui-panel > header button) { background: transparent; border-color: var(--rail-fg); color: var(--rail-fg); }
  :global(.admin-dashboard .ui-panel > header button:disabled) { background: transparent; color: var(--rail-muted); border: 1px dotted var(--rail-muted); }
  :global(.admin-dashboard .ui-summary-strip small) { color: var(--muted); font-size: var(--text-caption); overflow-wrap: anywhere; }
  :global(.admin-dashboard .ui-summary-strip strong.word) { font-family: var(--font-ui); }
  :global(.admin-dashboard .word[data-tone="good"]) { color: var(--good); }
  :global(.admin-dashboard .word[data-tone="warn"]) { color: var(--warn); }
  :global(.admin-dashboard .word[data-tone="bad"]) { color: var(--bad); }
</style>
