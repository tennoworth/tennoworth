<script lang="ts">import { pages } from '../../features/market/pages';</script>
<nav class="ui-toolbar guide-links" aria-label="Selling guides">
  <span class="caption" aria-hidden="true">Selling guides</span>
  {#each pages as page}<a href={page.path}>{page.kind === 'desktop' ? 'Windows, Linux + Steam Deck app' : page.heading}</a>{/each}
</nav>

<style>
  .caption { font: 600 var(--text-caption)/1rem var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
</style>
