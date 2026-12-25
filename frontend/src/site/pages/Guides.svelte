<script lang="ts">
  import { pages } from '../../features/market/pages';
  const about: Record<string, string> = {
    decisions: 'Start with spare items people are already buying',
    troubleshooting: 'Status, visibility and price, in that order',
    sets: 'When the whole set is worth more than its parts',
    ducats: 'What each part costs you in platinum',
  };
</script>

<section class="wrap tw" id="guides" aria-labelledby="guides-title">
  <div class="rail"><h2 id="guides-title">Selling guides</h2></div>
  <ul>
    {#each pages.filter(page => page.kind !== 'desktop') as page (page.path)}
      <li><a href={page.path}>{page.heading}<small>{about[page.kind]}</small></a></li>
    {/each}
  </ul>
</section>

<style>
  section { display: flex; flex-direction: column; scroll-margin-top: var(--s3); }
  ul { flex: 1; display: grid; list-style: none; margin: 0; padding: 0; }
  li + li { border-top: 1px var(--rule) var(--hairline); }
  li { display: grid; }
  li a { display: grid; align-content: center; border: 0; padding: var(--s3) var(--inset); color: var(--fg); font: 500 var(--text-body)/1.4 var(--font-body); text-decoration: none; }
  li a:hover { background: var(--hover); }
  li a:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }
  small { display: block; font: 400 var(--text-control)/1.4 var(--font-body); color: var(--muted); }
</style>
