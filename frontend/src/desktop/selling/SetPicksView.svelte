<script lang="ts">
  import { fitTable } from '../../ui/table-fit';
import type { Snippet } from 'svelte';
import type { InventoryController } from '../inventory/controller.svelte';
import type { DomainResult } from './domain-result.svelte';
import type { SetReco, Verdict } from '../../contracts/generated/domain';
import { plat, wfmItemUrl } from '../../ui/format';
import BuildVsBuy from './BuildVsBuy.svelte';
import ItemArt from '../../ui/ItemArt.svelte';
import Rich from '../../ui/Rich.svelte';
import { t } from '../../i18n/i18n.svelte';
import { NOTE_LABEL, setAdvice } from './advice';
import type { SetPick } from './set-picks.svelte';
import type { ListingCandidate } from '../../contracts/listing';
  let { inventory, setSurfaceAge, keepSection, guidanceUnavailable, setResult, setRecos, adviceMap, onretry, picks, toList = 0, picksPending = false, picksError = null, canList, blockReason = null, checkLabel, oncheck, onlist, empty = null, marketNotice, onkeep, onscan }: {
    inventory: InventoryController;
    setSurfaceAge: string | null;
    keepSection: Snippet;
    guidanceUnavailable: boolean;
    setResult: DomainResult<SetReco[]>;
    setRecos: SetReco[];
    adviceMap: Map<string, Verdict>;
    onretry: () => void;
    /** What each row tells the player to do and the rows it lists, by set. */
    picks: ReadonlyMap<string, SetPick>;
    /** What the rows say to list now, together. */
    toList?: number;
    /** Sell has not scored the parts yet, so no row can say what to do. */
    picksPending?: boolean;
    picksError?: string | null;
    /** Listing quantities are checked; otherwise `blockReason` says why not
     *  and `oncheck` clears it. */
    canList: boolean;
    blockReason?: string | null;
    checkLabel: string;
    oncheck: () => void;
    onlist: (rows: ListingCandidate[]) => void;
    /** Why there is no row; null while that is worked out. */
    empty?: 'scan' | 'unknown' | 'held' | 'none' | null;
    /** Shown in place of the picks while there are no prices to judge by. */
    marketNotice?: Snippet;
    onkeep?: () => void;
    onscan?: () => void;
  } = $props();
  let error = $derived(setResult.error ?? picksError);
  // Each comparison is a native calculation over the snapshot, so it runs
  // when its section is first opened rather than for every collapsed row.
  let buildOpened = $state<Record<string, boolean>>({});
  // A complete set's row sells the sets only when they beat their parts
  // (planners::sells_as_set, the answer Sell and Trade Session give).
  const sellsSets = (r: SetReco) => r.kind === 'complete-with-extras' && r.set_wins === true;
  const partName = (r: SetReco, name: string) => name.startsWith(`${r.set_name} `) ? name.slice(r.set_name.length + 1) : name;
  /** The parts the row says to list: none that wait, unless all do. */
  function listedSpares(r: SetReco) {
    const pick = picks.get(r.set_slug);
    return (r.spares ?? []).filter((s) => pick?.action === 'wait' || !pick?.waits.some((w) => w.slug === s.slug));
  }
  const setWaits = (r: SetReco) => !!picks.get(r.set_slug)?.waits.some((w) => w.slug === r.set_slug);
  function spareList(r: SetReco): string {
    return listedSpares(r).map((s) => `${partName(r, s.name)}${s.count > 1 ? ` ×${s.count}` : ''}`).join(', ');
  }
  /** Copies of the listed parts the unfinished set still needs. */
  function keptBack(r: SetReco): number {
    const listed = new Set((r.spares ?? []).map((s) => s.slug));
    return r.parts.reduce((n, p) => n + (listed.has(p.slug) ? p.required : 0), 0);
  }
  /** Missing parts the player does own, in copies a rule or a listing holds. */
  function heldMissing(r: SetReco): string {
    const owned = (slug: string) => [...inventory.resolved.owned.values()].reduce((n, row) => n + (row.slug === slug && !row.subtype ? row.count : 0), 0);
    return (r.missing ?? []).filter((m) => owned(m.slug) > (r.parts.find((p) => p.slug === m.slug)?.count ?? 0)).map((m) => partName(r, m.name)).join(', ');
  }
  const DO = { complete_set: 'sets.completeSet', sell_sets: 'sets.sellSets', list_parts: 'sets.listParts', list_spares: 'sets.listSpares', wait: 'table.verdict.wait' } as const;

</script>

      <section data-shell class="view-header">
        <h2 data-shell>{t('sets.title')}</h2>
        <p data-shell class="lede">
          {t('sets.lede', { count: Object.keys(inventory.market?.set_to_parts ?? {}).length })}
          {#if setSurfaceAge}
            <span data-shell class="warn">{t('sets.dataAge', { age: setSurfaceAge })}</span>
          {/if}
        </p>
        {#if setResult.phase === 'done' && !guidanceUnavailable && !picksPending && !error && setRecos.length > 0}
          <div data-shell class="vh-end">
            <div data-shell class="ui-totals" role="group" aria-label={t('sets.summary')}>
              <div data-shell class="cell"><span data-shell class="k">{t('sets.opportunities')}</span><span data-shell class="v">{setRecos.length}</span></div>
              {#if toList > 0}<div data-shell class="cell"><span data-shell class="k">{t('sets.toList')}</span><span data-shell class="v">{plat(toList)}<span data-shell class="unit">p</span></span></div>{/if}
            </div>
            {#if !canList && setRecos.some((r) => picks.get(r.set_slug)?.rows.length)}<button type="button" class="btn" title={blockReason} onclick={oncheck}>{checkLabel}</button>{/if}
          </div>
        {/if}
      </section>
      {@render keepSection()}
      {#if marketNotice}{@render marketNotice()}
      {:else if guidanceUnavailable || (empty === 'unknown' && !setRecos.length && !error)}<p class="muted">{t('sets.waiting')}</p>
      {:else if setResult.phase === 'loading' || (picksPending && setRecos.length > 0)}
        <div class="ui-notice" role="status">{t('sets.calculating')}</div>
      {:else if error}
        <div class="ui-notice" data-tone="bad" role="alert">{t('sets.unavailable', { error })} <button class="btn" onclick={onretry}>{t('sets.retry')}</button></div>
      {:else if setRecos.length > 0}
        <section data-shell class="wrap tw set-recos">
          <div data-shell class="rail"><h3 data-shell>{t('sets.panel')}</h3><span data-shell class="exp">{t('sets.count', { count: setRecos.length })}</span></div>
          <!-- A table like other ranked lists, so net plat and set volume
               compare down a column; Do opens the listing review with what the row names. -->
          <div data-shell class="scroll" {@attach fitTable}>
          <table data-shell class="tw set-table">
            <thead data-shell><tr data-shell><th data-shell class="l set-name">{t('sets.col.set')}</th><th data-shell class="l verb">{t('sets.col.do')}</th><th data-shell title={t('sets.valueHelp')}>{t('sets.col.value')}</th><th data-shell>{t('sets.col.volume')}</th><th data-shell class="l reco-detail">{t('sets.col.detail')}</th></tr></thead>
            <tbody data-shell>
          {#each setRecos as r, i (r.set_slug)}
            {const av = $derived(setAdvice(adviceMap.get(r.set_slug), inventory.market?.items?.[r.set_slug]))}
            {const pick = $derived(picks.get(r.set_slug))}
            {const waiting = $derived(r.kind === 'near-complete' && av?.verdict === 'wait' ? [{ name: r.set_name, why: av.why }] : pick?.waits ?? [])}
            {const judged = $derived(r.kind === 'near-complete' || sellsSets(r))}
            <tr data-shell data-report-item={r.set_slug} data-report-name={r.set_name}>
              <td data-shell class="l set-name">
                <span data-shell class="rank">{i + 1}</span>
                <ItemArt slug={r.set_slug} name={r.set_name} />
                <a data-shell href={wfmItemUrl(r.set_slug)} target="_blank" rel="noopener noreferrer">{r.set_name}</a>
                <span data-shell class="kind kind-{r.kind}">
                  {#if r.kind === 'near-complete'}
                    <span data-shell>{t('sets.ownParts', { owned: r.parts.reduce((n, p) => n + Math.min(p.count, p.required), 0), required: r.parts.reduce((n, p) => n + p.required, 0) })}</span>
                  {:else if r.kind === 'complete-with-extras'}
                    {r.set_wins === false ? t('sets.partsWin') : t('sets.fullSets', { count: r.sets ?? 0 })}
                  {:else}
                    {t('sets.duplicates', { count: r.extras ?? 0 })}
                  {/if}
                </span>
                <!-- The Sell table's answer, shown only on a row that sells or completes a set,
                     since it judges the set; no opinion shows nothing. -->
                {#if av?.verdict && judged}
                  <span data-shell class="tag advice {av.verdict === 'sell' ? 'advice-sell_now' : 'wait'}" title={av.title}>
                    {t(av.verdict === 'sell' ? 'table.verdict.sell' : 'table.verdict.wait')}<span class="visually-hidden">: {av.why}</span>
                  </span>
                {:else if av?.note && judged}
                  <span data-shell class="tag advice {av.note}" title={av.title}>
                    {t(NOTE_LABEL[av.note])}<span class="visually-hidden">: {av.why}</span>
                  </span>
                {/if}
              </td>
              <td data-shell class="l verb">
                {#if pick && pick.action !== 'complete_set'}
                  {#if pick.action === 'wait'}<span data-shell class="do-wait">{t('table.verdict.wait')}</span>{/if}
                  {const label = $derived(t(pick.action === 'wait' ? 'sets.listAnyway' : DO[pick.action]))}
                  <button type="button" class={['btn', { ghost: pick.action === 'wait' }]} aria-label="{label}: {r.set_name}" disabled={!canList || !pick.rows.length} title={canList ? undefined : blockReason} onclick={() => onlist(pick.rows)}>{label}</button>
                {:else if pick}{t(DO.complete_set)}{/if}
              </td>
              <td data-shell class={['price', { ghost: pick?.waiting }]}>{r.kind === 'near-complete' ? '+' : ''}{plat(pick?.plat ?? r.net_plat)}<span data-shell class="unit">p</span></td>
              <td data-shell>
                {#if r.set_vol !== undefined && (r.kind === 'near-complete' || sellsSets(r))}
                  {#if r.set_vol < 1}
                    <span data-shell class="set-liq cold" title={t('sets.rarelyTitle')}>{t('sets.rarely')}<span class="visually-hidden">{t('sets.rarelySr')}</span></span>
                  {:else if r.set_vol < 5}
                    <span data-shell class="set-liq thin" title={t('sets.thinTitle')}>{t('sets.thin', { count: r.set_vol })}<span class="visually-hidden">{t('sets.thinSr')}</span></span>
                  {:else}
                    <span data-shell class="set-liq moving" title={t('sets.healthy')}>{r.set_vol}</span>
                  {/if}
                {:else if r.sell_vol !== undefined}{r.sell_vol}
                {:else}<span data-shell class="muted">-</span>{/if}
              </td>
              <td data-shell class="l reco-detail">
                {#if r.kind === 'near-complete'}
                  {const ownedCount = $derived(r.parts.reduce((n, p) => n + Math.min(p.count, p.required), 0))}
                  <Rich text={t('sets.buy', { parts: (r.missing ?? []).map((m) => `${m.quantity > 1 ? `${m.quantity}× ` : ''}${m.name}`).join(' + '), cost: plat(r.missing_cost), ask: plat(r.set_price) })} />
                  <span data-shell><Rich text={t('sets.uplift', { count: ownedCount, uplift: plat(r.net_plat), parts: plat(r.parts_price) })} /></span>
                  {const held = $derived(heldMissing(r))}
                  {#if held}<span data-shell>{t('sets.missingHeld', { parts: held })}</span>{/if}
                  {#if r.set_top_buy !== undefined && r.instant_uplift !== undefined}
                    <Rich text={t(r.instant_uplift >= 0 ? 'sets.instantGain' : 'sets.instantLoss', { bid: r.set_top_buy, amount: plat(Math.abs(r.instant_uplift)) })} />
                  {/if}
                {:else if r.kind === 'complete-with-extras'}
                  {#if sellsSets(r)}
                    <Rich text={t(setWaits(r) ? 'sets.wholeWaits' : 'sets.sellWhole', { count: r.sets ?? 0, ask: plat(r.set_price) })} />
                    {#if listedSpares(r).length}<Rich text={t('sets.sparesBeside', { plat: plat(pick?.partsPlat ?? r.extras_plat), parts: spareList(r) })} />{/if}
                  {:else if r.set_wins === false}
                    <Rich text={t('sets.partsBeatSet', { plat: plat(pick?.partsPlat ?? r.net_plat), parts: spareList(r) })} />
                  {:else}
                    <!-- No set price, so no verdict: the parts are what can be listed. -->
                    <Rich text={t('sets.noSetPrice', { plat: plat(pick?.partsPlat ?? r.net_plat), parts: spareList(r) })} />
                  {/if}
                {:else}
                  <Rich text={t('sets.duplicateParts', { count: listedSpares(r).reduce((n, s) => n + s.count, 0), plat: plat(pick?.partsPlat ?? r.extras_plat), parts: spareList(r) })} />
                  {t('sets.keptBack', { count: keptBack(r) })}
                {/if}
                {#if waiting.length}<span data-shell>{t('sets.waits', { items: waiting.map((w) => `${partName(r, w.name)} (${w.why})`).join(', ') })}</span>{/if}
                <!-- The third option the spread above cannot express: buy only
                     what you lack and foundry the rest. Only for sets you are
                     actually assembling - on a spares play there is nothing to
                     build. -->
                {#if r.kind === 'near-complete' && inventory.market?.set_to_parts?.[r.set_slug]}
                  <details data-shell class="build-vs-buy" ontoggle={(event) => { if (event.currentTarget.open) buildOpened[r.set_slug] = true; }}>
                    <summary data-shell>{t('sets.buildOrBuy')}</summary>
                    {#if buildOpened[r.set_slug]}
                      <BuildVsBuy
                        setSlug={r.set_slug}
                        setName={r.set_name}
                        parts={inventory.market.set_to_parts[r.set_slug].parts}
                        market={inventory.market}
                        owned={inventory.resolved.owned}
                      />
                    {/if}
                  </details>
                {/if}
              </td>
            </tr>
          {/each}
            </tbody>
          </table>
          </div>
        </section>
      {:else if empty}
        <div data-shell class="card ui-panel empty">
          <div data-shell>
            <strong data-shell>{t(empty === 'held' ? 'sets.heldTitle' : 'sets.noneTitle')}</strong>
            <p data-shell class="muted">{t(empty === 'held' ? 'sets.heldBody' : empty === 'scan' ? 'sets.scanBody' : 'sets.noneBody')}</p>
          </div>
          {#if empty === 'held' && onkeep}<button type="button" class="btn" onclick={onkeep}>{t('keep.change')}</button>
          {:else if empty === 'scan' && onscan}<button type="button" class="btn" onclick={onscan}>{t('listing.action.scan')}</button>{/if}
        </div>
      {/if}

