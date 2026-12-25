<script lang="ts">
  import type { Market } from '../../contracts/data';
  import { dispositionChanges } from '../../domain/market-browse';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { tableNavigation } from '../../ui/keyboard.svelte';
  import { fitTable } from '../../ui/table-fit';

  let { market }: { market: Market } = $props();
  const PREVIEW = 10;
  let all = $state(false);
  let changes = $derived(dispositionChanges(market, 12));

  function delta(from: number, to: number): string {
    const d = to - from;
    return `${d > 0 ? '+' : ''}${d.toFixed(2)}`;
  }
  function seenDate(iso: string): string {
    const at = Date.parse(iso);
    return Number.isFinite(at) ? new Date(at).toLocaleDateString(formatLocale(), { month: 'short', day: 'numeric' }) : '';
  }
</script>

<section class="wrap tw dispo" data-testid="dispo-changes">
  <div class="rail">
    <h3>{t('market.dispoTitle')}</h3>
    <span class="exp">{t('market.dispoAbout')}</span>
  </div>
  <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => t('market.dispoTable'))}>
    <table class="tw fixed dispo-table">
      <colgroup><col /><col style="width:8rem" /><col style="width:4rem" /><col style="width:5rem" /></colgroup>
      <thead><tr>
        <th class="l">{t('market.col.weapon')}</th>
        <th title={t('market.col.dispositionHelp')}>{t('market.col.disposition')}</th>
        <th>Δ</th>
        <th title={t('market.col.seenHelp')}>{t('market.col.seen')}</th>
      </tr></thead>
      <tbody>
        {#each all ? changes : changes.slice(0, PREVIEW) as c (c.slug + c.seen_at)}
          <tr>
            <td class="l">{c.name}</td>
            <td class={{ up: c.to > c.from, down: c.to < c.from }} title={t('market.dispoMove', { from: c.from.toFixed(2), to: c.to.toFixed(2) })}>{c.from.toFixed(2)} → <strong>{c.to.toFixed(2)}</strong></td>
            <td class={{ up: c.to > c.from, down: c.to < c.from }}>{delta(c.from, c.to)}</td>
            <td>{seenDate(c.seen_at)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  {#if changes.length > PREVIEW}
    <div class="line"><span class="exp">{all ? t('market.all', { count: changes.length }) : t('market.topOf', { shown: PREVIEW, total: changes.length })}</span><span class="grow"></span><button type="button" class="btn xs" aria-expanded={all} onclick={() => (all = !all)}>{all ? t('market.showTop', { count: PREVIEW }) : t('market.showAll', { count: changes.length })}</button></div>
  {/if}
</section>

<style>
  .dispo-table { min-width: 34rem; }
  .dispo-table strong { font-weight: 600; }
</style>
