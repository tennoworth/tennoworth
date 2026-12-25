<script lang="ts">
  // "Someone offered me 200p - is that good, and should I reroll instead?"
  //
  // Never "this riven is worth N": the price comes from the USER. What we add
  // is where the offer sits in DE's weekly range for the weapon and what a
  // reroll would cost. That range covers every roll, so nothing here calls an
  // offer fair or good: it points to the live listings instead. Players'
  // reported prices are printed beside it and change no word of the answer.
  import { appraise, playersSample } from '../../domain/riven-appraise';
  import { bandForRiven } from '../../domain/rivens';
  import type { OwnedRiven } from '../../domain/rivens';
  import type { Market } from '../../contracts/data';
  import type { CommunityRivenPrice } from '../../contracts/price-reports';
  import { t } from '../../i18n/i18n.svelte';
  import { richParts } from '../../i18n/message';
  import { plat } from '../../ui/format';
  import { busy } from '../../ui/keyboard-actions';
  import Rich from '../../ui/Rich.svelte';
  import type { AppraisalCaveat } from '../../domain/riven-appraise';
  import type { MessageKey } from '../../i18n/en';
  import { pricePosition } from './price-scale';

  const CAVEAT_KEY = {
    'no-data': 'offer.caveat.no-data', spliced: 'offer.caveat.spliced', rare: 'offer.caveat.rare',
  } as const satisfies Record<Exclude<AppraisalCaveat, 'band' | 'skewed'>, MessageKey>;
  const VERDICT = { sellable: 'riven.roll.sellable', almost: 'riven.roll.almost', weak: 'offer.weakName' } as const;

  let {
    riven,
    market,
    verdict,
    players,
    fetching,
    oncomps,
  }: {
    riven: Pick<OwnedRiven, 'slug' | 'rerolls'>;
    market: Market | null;
    /** The roll guide's verdict; null for a roll it does not rate. */
    verdict: keyof typeof VERDICT | null;
    /** What players reported for this weapon under that verdict. */
    players: CommunityRivenPrice | null;
    /** A sample of live listings is being fetched. */
    fetching: boolean;
    /** Open this riven's comparable listings. */
    oncomps: () => void;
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
  let result = $derived(appraise(offer, band, riven.rerolls, locked, verdict ?? undefined));
  let sample = $derived(players ? playersSample(players.week, players.contributors, Date.now()) : null);
  let rollName = $derived(verdict ? t(VERDICT[verdict]) : '');

  interface Band { source: 'de' | 'players'; label: string; text: string; from: number | null; to: number | null; at: number }
  let bands = $derived.by<Band[]>(() => {
    const d = result.dist;
    if (!d) return [];
    const ranged = d.min > 0 && d.max >= d.min;
    const median = (price: number) => t('offer.median', { price: plat(price) });
    const rows: Band[] = [{
      source: 'de',
      label: t('offer.row.weapon'),
      text: (ranged ? `${plat(d.min)}–${plat(d.max)}p · ` : '') + median(d.median),
      from: ranged ? d.min : null, to: ranged ? d.max : null, at: d.median,
    }];
    if (players) rows.push({
      source: 'players',
      label: t('offer.row.players', { verdict: rollName }),
      text: `${t('offer.halfSold', { low: plat(players.p25), high: plat(players.p75) })} · ${median(players.median)}`,
      from: players.p25, to: players.p75, at: players.median,
    });
    return rows;
  });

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
    <div class="scale" data-testid="offer-scale">
      {#each bands as b (b.source)}
        <span class="name" data-source={b.source}>{b.label}</span>
        <span class="value" data-source={b.source}>{b.text}</span>
        <span class="bar" data-source={b.source} aria-hidden="true">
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
    {#if result.placement}
      <p class="read" data-testid="offer-answer">
        <strong>{t(`offer.place.${result.placement}`)}</strong>.
        {t('offer.basis')}
        {#if result.maySellHigher}{t('offer.maySellHigher')}{/if}
        {#each richParts(t('offer.compare', { comps: t('riven.comps') })) as part, i (i)}{#if part.tag}<button type="button" class="comps-link" onclick={oncomps} {@attach busy(() => fetching)}>{part.text}</button>{:else}{part.text}{/if}{/each}
      </p>
    {/if}
    {#if players && sample}
      <p class="read" data-testid="offer-players">
        {t('offer.players', { count: players.contributors, price: plat(players.median), verdict: rollName, week: players.week })}
        {#if sample.few}{t('offer.players.few')}{/if}
        {#if !sample.recent}{t('offer.players.old')}{/if}
      </p>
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
      {#each result.caveats as c (c)}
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
  .comps-link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .comps-link:global([aria-disabled='true']) {
    color: var(--muted);
    cursor: default;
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
