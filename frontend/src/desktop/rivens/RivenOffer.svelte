<script lang="ts">
  // "Someone offered me 200p - is that good, and should I reroll instead?"
  //
  // Never "this riven is worth N": the price comes from the USER. What we add
  // is where the offer sits against what players reported selling rolls with
  // this verdict for and against DE's weekly range for the weapon, which of
  // the two the answer rests on, and what a reroll would cost.
  import { appraise } from '../../domain/riven-appraise';
  import { bandForRiven } from '../../domain/rivens';
  import type { OwnedRiven } from '../../domain/rivens';
  import type { Market } from '../../contracts/data';
  import type { CommunityRivenPrice } from '../../contracts/price-reports';
  import { t } from '../../i18n/i18n.svelte';
  import { plat } from '../../ui/format';
  import Rich from '../../ui/Rich.svelte';
  import type { AppraisalCaveat } from '../../domain/riven-appraise';
  import type { MessageKey } from '../../i18n/en';
  import { pricePosition } from './price-scale';

  const CAVEAT_KEY = {
    'no-data': 'offer.caveat.no-data', desirability: 'offer.caveat.desirability',
    spliced: 'offer.caveat.spliced', rare: 'offer.caveat.rare',
  } as const satisfies Record<Exclude<AppraisalCaveat, 'band' | 'skewed'>, MessageKey>;
  const VERDICT = { sellable: 'riven.roll.sellable', almost: 'riven.roll.almost', weak: 'offer.roll.weakName' } as const;

  const PLAYERS_READ = { below: 'offer.roll.below', fair: 'offer.roll.fair', above: 'offer.roll.above' } as const;

  let {
    riven,
    market,
    verdict,
    players,
  }: {
    riven: Pick<OwnedRiven, 'slug' | 'rerolls'>;
    market: Market | null;
    /** The roll guide's verdict; null for a roll it does not rate. */
    verdict: keyof typeof VERDICT | null;
    /** What players reported for this weapon under that verdict. */
    players: CommunityRivenPrice | null;
  } = $props();

  // A number input binds a number, or null while the box is empty or not a
  // number, so "no offer entered" stays distinct from an offer of 0p.
  let offerValue = $state<number | null>(null);
  let offer = $derived(offerValue != null && Number.isFinite(offerValue) && offerValue > 0 ? offerValue : null);

  // DE's inventory data has not yet been seen carrying a lock, so the owner
  // says whether one is set. A spliced trait does not count: it stays in place
  // without doubling the cost.
  let locked = $state(false);

  let band = $derived(bandForRiven(riven, market?.riven_stats));
  let result = $derived(appraise(offer, band, riven.rerolls, locked, verdict ? { verdict, players, now_ms: Date.now() } : undefined));
  let roll = $derived(result.roll);
  let rollName = $derived(verdict ? t(VERDICT[verdict]) : '');

  /** The answer in one line. A read on DE's range alone keeps the placement in
   *  front, since the range is what it rests on. */
  let answer = $derived.by<{ lead: string; rest: string } | null>(() => {
    if (!result.placement || !result.verdict) return null;
    const read = roll?.verdict;
    if (read === 'disputed') return { lead: t('offer.roll.disputed'), rest: '' };
    if (read === 'may-sell-higher') return { lead: t('offer.roll.higher'), rest: '' };
    if (read === 'may-sell-lower') return { lead: t('offer.roll.lower'), rest: '' };
    if (roll?.basis === 'players' && (read === 'below' || read === 'fair' || read === 'above')) {
      return { lead: t(PLAYERS_READ[read], { verdict: rollName }), rest: '' };
    }
    return { lead: t(`offer.place.${result.placement}`), rest: t(`offer.verdict.${result.verdict}`) };
  });
  /** Another look is worth more than the app's answer here. */
  let compare = $derived(roll != null && ['below', 'disputed', 'may-sell-higher', 'may-sell-lower'].includes(roll.verdict ?? ''));

  interface Band { label: string; text: string; from: number | null; to: number | null; at: number }
  let bands = $derived.by<Band[]>(() => {
    const d = result.dist;
    if (!d) return [];
    const ranged = d.min > 0 && d.max >= d.min;
    const median = (price: number) => t('offer.median', { price: plat(price) });
    const rows: Band[] = [{
      label: t('offer.row.weapon'),
      text: (ranged ? `${plat(d.min)}–${plat(d.max)}p · ` : '') + median(d.median),
      from: ranged ? d.min : null, to: ranged ? d.max : null, at: d.median,
    }];
    const p = roll?.players;
    if (p) rows.push({
      label: t('offer.row.players', { verdict: rollName }),
      text: `${t('offer.halfSold', { low: plat(p.p25), high: plat(p.p75) })} · ${median(p.median)}`,
      from: p.p25, to: p.p75, at: p.median,
    });
    return rows;
  });
  let caveats = $derived(result.caveats.filter((c) => !(c === 'desirability' && roll?.players)));

  function caveatText(code: AppraisalCaveat): string {
    const d = result.dist;
    if (code === 'band') return t('offer.caveat.band', { pop: d?.pop ?? 0 });
    if (code === 'skewed') return t('offer.caveat.skewed', { avg: plat(d?.avg), median: plat(d?.median) });
    return t(CAVEAT_KEY[code]);
  }

  function rerollKey(locked: boolean, above: boolean) {
    if (locked) return above ? 'offer.rerollLocked' : 'offer.rerollLockedAtOrBelow';
    return above ? 'offer.reroll' : 'offer.rerollAtOrBelow';
  }
</script>

<div class="offer">
  <label>
    <span>{t('offer.offer')}</span>
    <input
      type="number"
      inputmode="numeric"
      min="1"
      step="1"
      placeholder={t('offer.plat')}
      bind:value={offerValue}
    />
  </label>
  <label class="lock">
    <input type="checkbox" bind:checked={locked} />
    <span>{t('offer.locked')}</span>
  </label>

  {#if result.unavailable}
    <p class="note">{caveatText(result.caveats[0])}</p>
  {:else if result.dist}
    <!-- One row per source on the range column's log scale, each with its
         values as text, so a mark and its label cannot come apart and labels
         never run into each other. -->
    <div class="scale" data-testid="offer-scale">
      {#each bands as b (b.label)}
        <span class="name">{b.label}</span>
        <span class="value">{b.text}</span>
        <span class="bar" aria-hidden="true">
          {#if b.from != null && b.to != null}
            <span class="span" style:left="{pricePosition(b.from)}%" style:width="{Math.max(pricePosition(b.to) - pricePosition(b.from), 0.5)}%"></span>
          {/if}
          <span class="mid" style:left="{pricePosition(b.at)}%"></span>
          {#if offer != null}<span class="guide" style:left="{pricePosition(offer)}%"></span>{/if}
        </span>
      {/each}
      {#if offer != null}
        <span class="name">{t('offer.row.yours')}</span>
        <span class="value">{plat(offer)}p</span>
        <span class="bar" aria-hidden="true"><span class="you" style:left="{pricePosition(offer)}%"></span></span>
      {/if}
    </div>

    {#if offerValue != null && offer == null}
      <p class="read">{t('offer.aboveZero')}</p>
    {/if}
    {#if answer}
      <p class="read" data-testid="offer-answer">
        <strong>{answer.lead}</strong>{#if answer.rest}{' - '}{answer.rest}{/if}.
        {#if compare}{t('offer.compare', { comps: t('riven.comps') })}{/if}
      </p>
      {#if roll}
        <p class="read" data-testid="offer-basis">
          {#if roll.players}
            {t('offer.basis.players', { count: roll.players.sellers, verdict: rollName, week: roll.players.week })}
            {#if roll.players.few}{t('offer.basis.few')}{/if}
            {t('offer.basis.weaponToo', { place: t(`offer.place.${result.placement!}`) })}
          {:else}
            {t('offer.basis.weapon')}
            {roll.staleWeek ? t('offer.basis.stale', { verdict: rollName, week: roll.staleWeek }) : t('offer.basis.none', { verdict: rollName })}
          {/if}
        </p>
      {/if}
    {/if}

    {#if result.reroll && offer != null}
      <!-- Two facts, no forecast. A reroll draws from the set of POSSIBLE
           rolls while DE publishes the SOLD ones, so nothing here - not a
           percentage, not even a "likely" - can say what a new roll will do.
           The reader draws the inference. -->
      <p class="read">
        <Rich text={t(rerollKey(locked, result.reroll.aboveMedian), { kuva: plat(result.reroll.kuva), median: plat(result.reroll.median) })} />
      </p>
    {/if}

    {#if result.skewed}
      <p class="note warnish">
        {t('offer.skewed')}
      </p>
    {/if}

    <ul class="caveats">
      {#if roll?.players}<li>{t('offer.caveat.players')}</li>{/if}
      {#each caveats as c (c)}
        <li>{caveatText(c)}</li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  /* The cell around this is a numeric column; sentences here read in the
     body face, and numbers keep the mono face where they are marked. */
  .offer {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    font-size: var(--text-control);
    font-family: var(--font-body);
  }
  label {
    display: flex;
    align-items: center;
    gap: var(--s2);
    color: var(--muted);
  }
  input[type='number'] {
    width: 6rem;
  }
  .scale {
    display: grid;
    grid-template-columns: max-content max-content minmax(8rem, 1fr);
    align-items: center;
    gap: var(--s1) var(--s3);
  }
  @container (max-width: 44rem) {
    .scale { grid-template-columns: minmax(0, 1fr); }
    .bar { margin-bottom: var(--s1); }
  }
  .name {
    color: var(--muted);
  }
  .value {
    color: var(--fg);
    font-family: var(--font-mono);
    font-variant-numeric: tabular-nums;
  }
  .bar {
    position: relative;
    height: 1rem;
  }
  .bar::before {
    content: '';
    position: absolute;
    inset: 50% 0 auto;
    border-top: 1px dotted var(--faint);
  }
  .span {
    position: absolute;
    top: 50%;
    border-top: 1px solid var(--muted);
  }
  .mid,
  .you {
    position: absolute;
    top: 3px;
    bottom: 3px;
    width: 2px;
    margin-left: -1px;
    background: var(--fg);
  }
  .you {
    width: 6px;
    height: 6px;
    top: calc(50% - 3px);
    margin-left: 0;
    transform: translateX(-50%);
  }
  .guide {
    position: absolute;
    inset-block: calc(-1 * var(--s1)) 0;
    border-left: 1px dotted var(--fg);
  }
  .read,
  .note {
    margin: 0;
    color: var(--muted);
  }
  .read strong,
  .read :global(b) {
    color: var(--fg);
  }
  .warnish {
    color: var(--warn);
  }
  .caveats {
    margin: 0;
    padding-left: var(--s4);
    color: var(--muted);
    font-size: var(--text-caption);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
</style>
