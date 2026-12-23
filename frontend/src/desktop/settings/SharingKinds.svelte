<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import type { SharingStatus } from '../../contracts/sharing';
  // What each level adds, in full whether or not it is on: a player reads this
  // before agreeing to it.
  let { status = null, historyOff = false }: {
    /** With a status each kind says whether it is sent; without one, which level adds it. */
    status?: SharingStatus | null;
    /** Diagnostics come from the problem history, so there are none without it. */
    historyOff?: boolean;
  } = $props();
  const KINDS = ['count', 'prices', 'diagnostics'] as const;
  const blocked = (kind: typeof KINDS[number]) => Boolean(status?.blocked.includes(kind));
  const sent = (kind: typeof KINDS[number]) => Boolean(status?.[kind]) && !blocked(kind) && !(kind === 'diagnostics' && historyOff);
</script>

<ul class="kinds" aria-label={t(status ? 'sharing.kinds' : 'sharing.eachLevel')}>
  {#each KINDS as kind (kind)}
    <li class={{ off: status && !sent(kind) }}>
      <b class={{ sent: sent(kind) }}>{status ? t(sent(kind) ? 'sharing.sent' : 'sharing.notSent') : t(`sharing.${kind}`)}</b>
      <div class="text">
        <div>{#if status}<strong>{t(`sharing.${kind}.kind`)}</strong>{' '}{/if}{t(`sharing.${kind}.what`)}</div>
        <!-- Consent from before riven sales were covered does not include them. -->
        {#if kind === 'prices' && !(status?.prices && !status.rivens)}<div class="more">{t('sharing.prices.rivens')}</div>{/if}
        <div class="more">{t(`sharing.${kind}.more`)}</div>
        {#if blocked(kind)}<div class="blocked">{t('sharing.blocked')}{#if kind === 'prices'}{' '}{t('sharing.blockedPrices')}{/if}</div>
        {:else if kind === 'diagnostics' && status?.diagnostics && historyOff}<div>{t('sharing.historyOff')}</div>{/if}
      </div>
    </li>
  {/each}
</ul>

<style>
  .kinds { list-style: none; margin: 0; padding: 0; border-top: 1px solid var(--hairline); }
  li { display: grid; grid-template-columns: 7.5rem minmax(0, 1fr); gap: var(--s3); padding: var(--s2) 0; border-bottom: 1px solid var(--hairline); font-size: var(--text-control); line-height: var(--leading-body); }
  b { font-weight: 600; overflow-wrap: anywhere; }
  b.sent::before { content: ""; display: inline-block; width: 9px; height: 9px; margin-right: var(--s2); background: currentColor; }
  strong { font-weight: 600; }
  .text { max-width: 75ch; color: var(--fg); overflow-wrap: anywhere; }
  .more, .off, .off .text { color: var(--muted); }
  .off .blocked { color: var(--fg); }
  .off b { font-weight: 400; }
  @media (max-width: 700px) { li { grid-template-columns: minmax(0, 1fr); gap: var(--s1); } }
</style>
