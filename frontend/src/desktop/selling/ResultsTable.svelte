<script lang="ts">
  import { offeredCopies } from '../../domain/sell-priority';
  import { focusLater, roving } from '../../ui/keyboard-actions';
  import { awaitData, rowGlide } from '../../ui/motion';
  import { columnCursor, fitNote, fitStep, fitTable, hidesAt, MAX_DROP_RANK, paneWidth as watchPaneWidth } from '../../ui/table-fit';
  import { keyboard, searchShortcut, tableNavigation } from '../../ui/keyboard.svelte';
  import DemandCell from './DemandCell.svelte';
  import ColumnGuide from './ColumnGuide.svelte';
  import { untrack, type Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import Sparkline from '../../ui/Sparkline.svelte';
  import { hasSparkline } from '../../ui/sparkline';
  import { plat, wfmItemUrl, ownedBreakdown, leveledNoteTitle, keptNoteTitle, inUseNoteTitle, tierText, loadoutNames, listNames } from '../../ui/format';
  import type { UsedBy } from '../../contracts/generated/domain';
  import { DUCAT_DEAL_PLAT_PER_100D, LIQUID_VOL } from '../../contracts/generated/web';
  import { shimmer } from '../../ui/shimmer';

  import type { ProtectionState } from '../../contracts/protection';
  import type { SellRow as Row, TableSort } from '../../contracts/selling';
  import type { SellSortKey } from '../../contracts/generated/web';
  import { useDisplay } from '../../ui/display.svelte';
  import ItemArt from '../../ui/ItemArt.svelte';
  import Missing from '../../ui/Missing.svelte';
  import AvgPrice from '../../ui/AvgPrice.svelte';
  import { avgIsMedian } from '../../domain/avg-basis';
  import { rowQuantity } from './row-quantity';
  import Rich from '../../ui/Rich.svelte';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { holdPlace } from '../../ui/hold-place';
  import Select from '../../ui/Select.svelte';
  import SlowToSell, { slowWhy } from '../../ui/SlowToSell.svelte';
  import { slowToSell } from '../../domain/slow-to-sell';
  import { ANSWER_LABEL, ANSWERS, answerOf, NOTE_HINT, NOTE_LABEL, rowAdvice, usedUpInSets, type Answer, type RowAdvice } from './advice';
  import type { MessageKey } from '../../i18n/en';

  interface ColumnBase {
    label: string;
    labelKey: MessageKey;
    align: 'left' | 'right';
    width: number;   // rem; 0 = takes the remainder
    /** Width from fit step SHORT_FROM_STEP, where the column's explanation
     *  line moves into its tooltip so rows keep one height. */
    shortWidth?: number;
    /** Hides from fit step `drop + 1` when the pane is too narrow (ui/table-fit.ts). */
    drop?: number;
    /** Starts a group of columns: holdings, the ranking, the market, the advice. */
    group?: true;
  }
  // A sortable column is one native can order by: a new one needs a
  // SellSortKey (market_domain::sell_filter) before it type-checks here.
  type SortableColumn = ColumnBase & { key: SellSortKey; noSort?: false };
  type ColumnDef = SortableColumn | (ColumnBase & { key: 'medians_7d' | 'usage'; noSort: true });
  type ColumnSpec = ColumnDef extends infer C ? C extends ColumnDef ? Omit<C, 'label'> : never : never;

  interface Props {
    results: Row[];
    allocation?: ProtectionState | null;
    quantityStatus?: boolean;
    estimatedGuidance?: boolean;
    deltas?: Map<string, number>;
    visibleColumns?: string[] | null;
    presetSort?: TableSort | null;
    /** The column order the rows arrive in. The table only chooses it: the
     *  rows come back from native in that order, so what "List on WFM"
     *  stages is the top of the same order. */
    sort?: TableSort;
    // The Columns menu: whether the visible set is the user's own, and where a
    // new choice goes (null = back to the preset's columns).
    columnsCustomized?: boolean;
    oncolumnschange?: (columns: string[] | null) => void;
    // Emits the rows the table's own name filter and badge chips leave (all
    // pages), in the order on screen, and whether either filter is active, so
    // the parent's "List on WFM" CTA stages what the user sees. That order is
    // the one the rows arrived in, unless a scan's order is being held.
    onfiltered?: (rows: Row[], filterActive: boolean) => void;
    // Controls inside the table border, three bars with one job each:
    // 1 scope = the parent's presets, then the name filter (ours) and the
    //   parent's Filters popover; 2 narrow = the parent's category toggles and
    //   active-filter chips, then badge chips; 3 = count, column tools and the
    //   parent's CTA. All optional so the table stands alone.
    scope?: Snippet;
    filters?: Snippet;
    categories?: Snippet;
    narrow?: Snippet;
    cta?: Snippet;
    // Top picks: rendered HERE (as a carved panel above the controls) so the
    // pick rows share this table's <colgroup> and their numbers sit exactly
    // over the columns below. The parent owns the pick set (snooze etc.) and
    // supplies the rail copy and the per-row reason/actions cell.
    picks?: Row[] | null;
    picksHead?: Snippet;
    // A pick's actions get their own column beside the item, so List stays
    // reachable when a narrow window scrolls the reason out of view.
    pickActions?: Snippet<[Row]>;
    pickReason?: Snippet<[Row]>;
    picksEmpty?: Snippet;
    /** Calculations are still running: hold the picks panel's place with
     *  placeholder rows, so the table does not drop when they arrive. */
    picksPending?: boolean;
    /** Whether Top picks is unfolded. */
    picksOpen?: boolean;
    /** Index of the first pick that no longer fits in today's trades; a
     *  divider row from `picksCutRow` goes above it. */
    picksCut?: number | null;
    picksCutRow?: Snippet;
    /** A pick row that is a receipt (hidden with Undo, or just listed). */
    pickReceipt?: (r: Row) => boolean;
    /** Quantity listed this session for a slug, shown beside Own. */
    listedFor?: (r: Row) => number | null;
    /** Lists a part that the bulk list leaves out, on its own; absent while
     *  nothing can be listed. */
    onlistpart?: (r: Row) => void;
    // Rendered in place of the table body when `results` is empty (the parent's
    // empty-state card), so the SCOPE/NARROW rows stay put and the presets stay
    // reachable while the cascade yields nothing.
    empty?: Snippet;
  }
  let {
    results, allocation = null, quantityStatus = false, estimatedGuidance = false, deltas = new Map(), visibleColumns = null, presetSort = null, sort = $bindable({ key: 'sell_score', dir: -1 }), onfiltered = undefined, columnsCustomized = false, oncolumnschange = undefined,
    scope = undefined, filters = undefined, categories = undefined, narrow = undefined, cta = undefined,
    picks = null, picksCut = null, picksCutRow = undefined, picksHead = undefined, pickActions = undefined, pickReason = undefined, picksEmpty = undefined, pickReceipt = undefined, listedFor = undefined, onlistpart = undefined, picksPending = false, picksOpen = $bindable(true),
    empty = undefined,
  }: Props = $props();
  const uid = $props.id();
  const badgePopoverId = `${uid}-badges`;

  // Picks panel collapse - session-only; the rail stays as a one-line reminder.

  let sortKey = $derived(sort.key);
  let sortDir = $derived(sort.dir);
  let filter = $state('');
  // What a rank holds back: its copies in use, and beside them the spares the
  // player keeps when Copies of every item covers ranked copies.
  const rankedHeld = (inUse: number, held: number) => {
    const spares = allocation?.keep_ranked ? held - inUse : 0;
    return [...(spares > 0 && !inUse ? [] : [t('table.inUse', { count: held - spares })]), ...(spares > 0 ? [t('table.keep', { count: spares })] : [])].join(' · ');
  };
  let pageSize = $state(20);
  let page = $state(0);
  // Compact/Comfortable row-height toggle. Session-only (not persisted) -
  // Compact is the denser default; Comfortable restores the shipped 8px cell padding.
  const display = useDisplay();

  // Filter chips: multi-select is OR ("show me vaulted and slow items"); empty = no filter.
  type PillKey = 'slow' | 'crowded' | 'vaulted' | 'vaulting-soon' | 'aug';
  // `what` is the chip's meaning, shown in its tooltip: the labels alone
  // read as insider shorthand.
  const PILL_DEFS: { key: PillKey; label: MessageKey; cls: string; what: MessageKey }[] = [
    { key: 'slow', label: 'table.slow', cls: 'slow', what: 'table.slow.what' },
    { key: 'crowded', label: 'table.pill.crowded', cls: 'crowded', what: 'table.pill.crowded.what' },
    { key: 'vaulted', label: 'table.pill.vaulted', cls: 'vaulted', what: 'table.pill.vaulted.what' },
    { key: 'vaulting-soon', label: 'table.pill.vaulting-soon', cls: 'vaulting-soon', what: 'table.pill.vaulting-soon.what' },
    { key: 'aug', label: 'table.pill.aug', cls: 'augment', what: 'table.pill.aug.what' },
  ];
  let activePills = $state<Set<PillKey>>(new Set());
  // Rows giving one answer in the Advice column, on top of the chips.
  let adviceFilter = $state<Answer | 'any'>('any');

  let filterFocused = $state(false);
  // The box shows filterDraft at once; filter, which re-sorts and re-pages
  // the whole table, follows once typing pauses rather than on every key.
  const FILTER_DELAY_MS = 150;
  let filterDraft = $state('');
  let filterTimer: ReturnType<typeof setTimeout> | undefined;
  function applyFilter(value: string): void {
    clearTimeout(filterTimer);
    filterTimer = undefined;
    if (value === filter) return;
    filter = value;
    page = 0;
    heldOrder = null;
  }
  function typeFilter(): void {
    clearTimeout(filterTimer);
    filterTimer = setTimeout(() => applyFilter(filterDraft), FILTER_DELAY_MS);
  }
  $effect(() => () => clearTimeout(filterTimer));
  let filterPulse = $state(0);

  function rowPills(r: Row): PillKey[] {
    const out: PillKey[] = [];
    if (slowToSell(r.volume_48h)) out.push('slow');
    if (r.crowded) out.push('crowded');
    if (r.vault_status === 'vaulted') out.push('vaulted');
    if (r.vault_status === 'vaulting-soon') out.push('vaulting-soon');
    if (r.is_augment) out.push('aug');
    return out;
  }

  function togglePill(key: PillKey, chip: HTMLElement): void {
    heldOrder = null;
    const next = new Set(activePills);
    if (next.has(key)) next.delete(key); else next.add(key);
    activePills = next;
    page = 0;
    // A chip with no rows goes once it is off; the next one, or the Advice
    // list, takes focus.
    const bar = chip.parentElement;
    const at = [...(bar?.querySelectorAll('.pill-chip') ?? [])].indexOf(chip);
    focusLater(() => {
      const left = [...(bar?.querySelectorAll<HTMLElement>('.pill-chip') ?? [])];
      return left[Math.min(at, left.length - 1)] ?? bar?.querySelector<HTMLElement>('[role="combobox"]');
    }, { ifDropped: true });
  }

  function setAdviceFilter(answer: Answer | 'any'): void {
    heldOrder = null;
    adviceFilter = answer;
    page = 0;
  }

  interface BadgeDef { cls: string; label: string; title: string; }

  // Ordered per-row fact tags, rendered as inline outlined chips next to the
  // item name. What to do about the row is the Advice column's alone. Capped
  // in the template to BADGE_CAP visible + a "+N" overflow trigger so a row
  // carrying every tag does not crowd the name; a verdict shown beside the
  // name takes one of those slots first. It moves there when the Advice
  // column is hidden, and on a set row, whose Advice cell holds set or parts.
  function rowBadges(r: Row, slowBesideName: boolean): BadgeDef[] {
    const out: BadgeDef[] = [];
    if (r.set) out.push({ cls: 'set', label: t('table.pill.set'), title: t('table.badge.set', { parts: r.set.parts }) });
    if (r.vault_status === 'vaulted') {
      out.push({ cls: 'vaulted', label: t('table.pill.vaulted'), title: t('table.badge.vaulted') });
    } else if (r.vault_status === 'vaulting-soon') {
      out.push({ cls: 'vaulting-soon', label: t('table.pill.vaulting-soon'), title: t('table.badge.vaultingSoon') });
    }
    if (r.subtype === 'intact' || r.subtype === 'exceptional' || r.subtype === 'flawless' || r.subtype === 'radiant') {
      out.push({ cls: 'relic-tag', label: t('table.badge.relic'), title: t('table.badge.relicTitle') });
    }
    if (r.is_augment) {
      out.push({ cls: 'augment', label: t('table.pill.aug'), title: t('table.badge.aug') });
    }
    if (slowBesideName && slowToSell(r.volume_48h)) {
      out.push({ cls: 'slow', label: t('table.slow'), title: slowWhy(r.volume_48h) });
    }
    if (r.crowded) {
      out.push({ cls: 'crowded', label: t('table.pill.crowded'), title: t('table.badge.crowded') });
    }
    return out;
  }
  const BADGE_CAP = 2;
  /** A set's verdict and a part's "in set" share the Advice column. */
  const hasAdviceCell = (r: Row) => !!(rowAdvice(r) || r.set || r.in_sets);

  const VERDICT_LABEL = { sell: 'table.verdict.sell', wait: 'table.verdict.wait' } as const;
  // Why parts won, when it was not the price: the set's margin or its market.
  function setVerdictTitle(set: NonNullable<Row['set']>): string {
    if (set.setWins) return t('table.set.winsTitle', { plat: Math.round(set.gap), vol: set.setVol });
    if (set.gap > 0) return t('table.set.closeTitle', { plat: Math.round(set.gap), vol: set.setVol });
    return t('table.set.partsWinTitle', { plat: Math.round(-set.gap) });
  }

  let columnsOpen = $state(false);
  $effect(() => {
    if (!columnsOpen) return;
    const click = (e: MouseEvent): void => {
      if (!(e.target as HTMLElement | null)?.closest('.col-chooser')) columnsOpen = false;
    };
    const key = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape') return;
      columnsOpen = false;
      document.querySelector<HTMLButtonElement>('.col-chooser > button')?.focus();
    };
    document.addEventListener('click', click, true);
    document.addEventListener('keydown', key);
    return () => { document.removeEventListener('click', click, true); document.removeEventListener('keydown', key); };
  });

  const USED_BY_CAP = 3;
  let openUsedBy = $state<Record<string, boolean>>({});

  // One list at a time, drawn once for the table: an item can sit in Top
  // picks and in the table below it at once.
  let openBadges = $state<{ key: string; label: string; badges: BadgeDef[] } | null>(null);
  let openBadgeOverflow = $derived(openBadges?.key ?? null);
  let badgeTrigger: HTMLElement | null = null;
  function toggleBadgeOverflow(key: string, e: MouseEvent, badges: BadgeDef[], label: string): void {
    e.stopPropagation();
    const trigger = e.currentTarget as HTMLElement;
    const same = openBadges?.key === key && badgeTrigger === trigger;
    badgeTrigger = trigger;
    openBadges = same ? null : { key, label, badges };
  }
  $effect(() => {
    if (!openBadgeOverflow) return;
    const handler = (e: MouseEvent): void => {
      const t = e.target as HTMLElement | null;
      if (!t?.closest('.badge-overflow-popover, .badge-overflow-btn')) openBadges = null;
    };
    const escape = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape' || e.defaultPrevented) return;
      e.preventDefault();
      openBadges = null;
      if (badgeTrigger?.isConnected) badgeTrigger.focus();
    };
    document.addEventListener('click', handler, true);
    document.addEventListener('keydown', escape);
    return () => { document.removeEventListener('click', handler, true); document.removeEventListener('keydown', escape); };
  });
  // The popover opens under its +N button, or above it when the window has
  // no room below, and follows the button while the table scrolls.
  function besideTrigger(node: HTMLElement) {
    const place = () => {
      const trigger = badgeTrigger;
      if (!trigger?.isConnected) return;
      const at = trigger.getBoundingClientRect();
      const box = node.getBoundingClientRect();
      const gap = 4;
      const below = at.bottom + gap + box.height <= window.innerHeight - gap;
      node.style.top = `${below ? at.bottom + gap : Math.max(gap, at.top - gap - box.height)}px`;
      node.style.left = `${Math.max(gap, Math.min(at.left, window.innerWidth - box.width - gap))}px`;
    };
    place();
    window.addEventListener('resize', place);
    window.addEventListener('scroll', place, true);
    return { destroy() { window.removeEventListener('resize', place); window.removeEventListener('scroll', place, true); } };
  }

  // Each filter counts the rows every other one leaves, as the tag line does
  // (sell_filter::available_tags), so nothing on offer leads to an empty table.
  const givesAnswer = (r: Row) => adviceFilter === 'any' || answerOf(r) === adviceFilter;
  const hasActivePill = (r: Row) => activePills.size === 0 || rowPills(r).some((p) => activePills.has(p));
  let named = $derived.by(() => {
    const f = filter.trim().toLowerCase();
    return f ? results.filter((r) => (r.name || r.slug).toLowerCase().includes(f)) : results;
  });

  let pillCounts = $derived.by(() => {
    const counts = new Map<PillKey, number>();
    for (const r of named.filter(givesAnswer)) {
      for (const p of rowPills(r)) counts.set(p, (counts.get(p) ?? 0) + 1);
    }
    return counts;
  });

  // The control stays while a search leaves no answer, so the row holds still.
  let hasAnswers = $derived(adviceFilter !== 'any' || results.some((r) => answerOf(r)));
  // An answer no row gives now is offered only while it is picked, so the
  // filter still names what it hides after a rescan.
  let adviceOptions = $derived.by(() => {
    const counts = new Map<Answer, number>();
    for (const r of named.filter(hasActivePill)) {
      const answer = answerOf(r);
      if (answer) counts.set(answer, (counts.get(answer) ?? 0) + 1);
    }
    return [
      { value: 'any' as const, label: t('table.advice.any'), hint: undefined },
      ...ANSWERS.filter((a) => counts.has(a) || a === adviceFilter)
        .map((a) => ({ value: a, label: t('table.advice.option', { answer: t(ANSWER_LABEL[a]), count: counts.get(a) ?? 0 }), hint: a === 'falling' || a === 'reprint' ? t(NOTE_HINT[a]) : undefined })),
    ];
  });

  let hasDeltas = $derived(deltas && deltas.size > 0);

  // Column help for the header tooltip and the Column guide: say what the
  // number actually means, its unit, and which direction is good.
  interface HelpEntry { text: MessageKey; args?: Record<string, number>; words?: Record<string, MessageKey>; unit?: MessageKey; dir?: MessageKey; }
  const HELP: Record<string, HelpEntry> = {
    name:           { text: 'table.help.name' },
    owned:          { text: 'table.help.owned', unit: 'table.unit.count' },
    delta:          { text: 'table.help.delta', unit: 'table.unit.count', dir: 'table.help.delta.dir' },
    avg_price:      { text: 'table.help.avg_price', unit: 'table.unit.plat', dir: 'table.help.avg_price.dir' },
    low_sell:       { text: 'table.help.low_sell', unit: 'table.unit.plat', dir: 'table.help.low_sell.dir' },
    top_buy:        { text: 'table.help.top_buy', unit: 'table.unit.plat', dir: 'table.help.top_buy.dir' },
    volume_48h:     { text: 'table.help.volume_48h', args: { volume: LIQUID_VOL }, unit: 'table.unit.trades48h', dir: 'table.help.volume_48h.dir' },
    ratio:          { text: 'table.help.ratio', unit: 'table.unit.ratio', dir: 'table.help.ratio.dir' },
    potential_plat: { text: 'table.help.potential_plat', unit: 'table.unit.plat', dir: 'table.help.potential_plat.dir' },
    raw_value:      { text: 'table.help.raw_value', unit: 'table.unit.plat', dir: 'table.help.raw_value.dir' },
    sell_score:     { text: 'table.help.sell_score', unit: 'table.unit.priority', dir: 'table.help.sell_score.dir' },
    ducats:         { text: 'table.help.ducats', unit: 'table.unit.ducats', dir: 'table.help.ducats.dir' },
    plat_per_100d:  { text: 'table.help.plat_per_100d', args: { limit: DUCAT_DEAL_PLAT_PER_100D }, unit: 'table.unit.platPer100Ducats', dir: 'table.help.plat_per_100d.dir' },
    medians_7d:     { text: 'table.help.medians_7d' },
    delta_90d_pct:  { text: 'table.help.delta_90d_pct', unit: 'table.unit.percent', dir: 'table.help.delta_90d_pct.dir' },
    usage:          { text: 'table.help.usage', args: { volume: LIQUID_VOL }, words: { fast: 'demand.fast', cheap: 'demand.cheap', niche: 'demand.niche', slow: 'demand.slow' }, unit: 'table.unit.percent' },
    advice:         { text: 'table.help.advice', dir: 'table.help.advice.dir' },
  };
  const explain = (help: HelpEntry) => t(help.text, { ...help.args, ...Object.fromEntries(Object.entries(help.words ?? {}).map(([name, word]) => [name, t(word)])) });
  const helpText = (key: string) => (HELP[key] ? explain(HELP[key]) : undefined);

  // Fixed-layout column widths (rem). A sortable column is at least as wide as
  // its label plus the sort arrow, measured in the uppercase header face: the
  // header is a focusable button, and a narrower cell let a sorted label spill
  // over its neighbour. Item takes the remainder, down to the ITEM_FLOOR_REM
  // floor that `floorRem` buys it; wider on bigger desks (the root font steps
  // at 1900/2500 widen the numeric block ~6% per step). Below the floor the
  // panel scrolls sideways rather than squeezing Item - and the floor is derived
  // per view, so a preset only ever pays for the columns it actually renders.
  const COLUMN_DEFS: ColumnSpec[] = [
    { key: 'name', labelKey: 'table.col.name', align: 'left', width: 0 },
    { key: 'owned', labelKey: 'table.col.owned', align: 'right', width: 7, group: true },
    { key: 'delta', labelKey: 'table.col.delta', align: 'right', width: 2.75, drop: 3 },
    { key: 'sell_score', labelKey: 'table.col.sell_score', align: 'right', width: 6.25, group: true },
    { key: 'avg_price', labelKey: 'table.col.avg_price', align: 'right', width: 4, drop: 2 },
    { key: 'low_sell', labelKey: 'table.col.low_sell', align: 'right', width: 5.75, group: true },
    { key: 'top_buy', labelKey: 'table.col.top_buy', align: 'right', width: 5.75, drop: 2 },
    { key: 'medians_7d', labelKey: 'table.col.medians_7d', align: 'left', width: 4.5, noSort: true, drop: 1 },
    { key: 'delta_90d_pct', labelKey: 'table.col.delta_90d_pct', align: 'right', width: 4.5, drop: 2 },
    { key: 'volume_48h', labelKey: 'table.col.volume_48h', align: 'right', width: 6.5, drop: 3 },
    { key: 'ratio', labelKey: 'table.col.ratio', align: 'right', width: 5.75, drop: 1 },
    { key: 'usage', labelKey: 'table.col.usage', align: 'left', width: 7.5, noSort: true, drop: 1 },
    { key: 'advice', labelKey: 'table.col.advice', align: 'left', width: 9.5, shortWidth: 5.5, drop: 3, group: true },
    { key: 'ducats', labelKey: 'table.col.ducats', align: 'right', width: 5.5 },
    { key: 'plat_per_100d', labelKey: 'table.col.plat_per_100d', align: 'right', width: 5, drop: 3 },
    { key: 'raw_value', labelKey: 'table.col.raw_value', align: 'right', width: 7, drop: 3 },
    { key: 'potential_plat', labelKey: 'table.col.potential_plat', align: 'right', width: 8.5 },
  ];
  let ALL_COLUMNS: ColumnDef[] = $derived(COLUMN_DEFS.map((c) => ({ ...c, label: t(c.labelKey) }) as ColumnDef));
  let trendColumn: ColumnDef = $derived(ALL_COLUMNS.find((c) => c.key === 'medians_7d')!);

  // Drop the delta column when no prior snapshot is loaded (it would be all
  // zeros); a preset's column allow-list keeps its order so the workflow's
  // signal columns come first.
  let columns: ColumnDef[] = $derived.by(() => {
    let cols = hasDeltas ? ALL_COLUMNS : ALL_COLUMNS.filter((c) => c.key !== 'delta');
    // The advice column earns its width only when some row has a verdict
    // (calendar-dated primes) - same drop-when-absent shape as delta.
    if (!results.some(hasAdviceCell)) cols = cols.filter((c) => c.key !== 'advice');
    if (Array.isArray(visibleColumns) && visibleColumns.length > 0) {
      const byKey = new Map<string, ColumnDef>(cols.map((c) => [c.key, c]));
      cols = visibleColumns.map((k) => byKey.get(k)).filter((c): c is ColumnDef => Boolean(c));
    }
    return cols;
  });

  let guideEntries = $derived(columns.filter((c) => HELP[c.key]).map((c) => {
    const help = HELP[c.key];
    return { key: c.key, label: c.label, text: explain(help), unit: help.unit && t(help.unit), dir: help.dir && t(help.dir) };
  }));

  // Columns this data can fill; Item is always shown so it is not offered.
  let choosableColumns = $derived(ALL_COLUMNS.filter((c) => c.key !== 'name'
    && (c.key !== 'delta' || hasDeltas) && (c.key !== 'advice' || results.some(hasAdviceCell))));
  function toggleColumn(key: string, show: boolean): void {
    // Start from the saved list, not the rendered one: Δ and Advice drop out of
    // the render when this data has none, and must survive in the choice.
    const current = visibleColumns?.length ? visibleColumns : ALL_COLUMNS.map((c) => c.key);
    oncolumnschange?.(show ? [...current, key] : current.filter((k) => k !== key));
  }

  /** Width the Item column keeps once every other visible column is paid for.
   *  Item is the one column a trader cannot do without, so it gets a floor
   *  rather than the leftovers. */
  const ITEM_FLOOR_REM = 20;
  /** From fit step 1 Item gives up part of its floor and long names wrap. */
  const ITEM_NARROW_REM = 13;

  // The same fit steps as every other table, worked out from the declared
  // widths: fixed layout cannot be measured into fitting.
  let paneWidth = $state(0);
  const rootRem = () => parseFloat(getComputedStyle(document.documentElement).fontSize) || 16;
  /** Advice keeps its reason line through step 1, which only narrows Item, and
   *  gives it up together with Trend at step 2: at the 1200px minimum the
   *  verdict alone fits beside the columns the window kept before. */
  const SHORT_FROM_STEP = 2;
  const widthAt = (c: ColumnDef, step: number) => (step >= SHORT_FROM_STEP ? c.shortWidth ?? c.width : c.width);
  const floorAt = (step: number) => columns.reduce((sum, c) => sum + (hidesAt(c.drop ?? 0, step) ? 0 : widthAt(c, step)), 0)
    + (step === 0 ? ITEM_FLOOR_REM : ITEM_NARROW_REM);
  let fitAt = $derived(paneWidth > 0 ? fitStep((step) => floorAt(step) * rootRem() <= paneWidth + 1, MAX_DROP_RANK + 1) : 0);
  let shownColumns = $derived(columns.filter((c) => !hidesAt(c.drop ?? 0, fitAt)));
  let adviceShort = $derived(fitAt >= SHORT_FROM_STEP);
  // Wherever the Advice column is not on screen (a preset or the Columns menu
  // left it out, or a fit step hid it), the verdict moves beside the name.
  let adviceBesideName = $derived(!shownColumns.some((c) => c.key === 'advice'));
  // Said under the sales figure where that column shows, else beside the name.
  let slowBesideName = $derived(!shownColumns.some((c) => c.key === 'volume_48h'));
  let fittedNote = $derived(fitNote(columns.filter((c) => hidesAt(c.drop ?? 0, fitAt)).map((c) => c.label)));
  let floorRem = $derived(floorAt(fitAt));

  // A preset can carry a default sort (the Ducats preset ranks by
  // plat-per-100-ducats ascending - best ducat trades first). Each press of a
  // preset hands over a new object and applies it again, so the preset's own
  // order comes back after a header click; the same object passed again (a
  // scan) leaves a held order alone.
  let appliedPresetSort: TableSort | null = null;
  // The sort a missing column pushed aside: the Advice column is absent until
  // the rows that fill it arrive, and the order the preset asked for returns
  // with it unless the player picked another meanwhile.
  let displacedSort: TableSort | null = null;
  $effect(() => {
    const next = presetSort;
    if (next == null) return;
    untrack(() => {
      if (next === appliedPresetSort) return;
      appliedPresetSort = next;
      displacedSort = null;
      sort = { key: next.key, dir: next.dir }; heldOrder = null;
    });
  });

  // If the current sort column gets hidden by a preset switch, fall back to the
  // first visible sortable column. The sortKey write stays inside untrack()
  // so the fallback cannot re-fire this effect.
  $effect(() => {
    const cols = columns;
    untrack(() => {
      if (displacedSort && cols.some((c) => c.key === displacedSort!.key)) {
        sort = displacedSort; displacedSort = null; heldOrder = null;
        return;
      }
      if (!cols.find((c) => c.key === sortKey)) {
        const fallback = cols.find((c): c is SortableColumn => c.align === 'right' && !c.noSort);
        if (fallback) { displacedSort ??= sort; sort = { key: fallback.key, dir: sort.dir }; heldOrder = null; }
      }
    });
  });

  function setSort(key: SellSortKey): void {
    displacedSort = null;
    heldOrder = null;
    if (sortKey === key) sort = { key: sortKey, dir: sortDir === 1 ? -1 : 1 };
    else sort = { key, dir: key === 'name' ? 1 : -1 };
  }

  function rowDelta(r: Row): number {
    // Deltas key by slug|subtype so radiant and intact relic counts don't collide.
    return deltas.get(r.key ?? r.slug) ?? 0;
  }

  let filtered = $derived(named.filter((r) => givesAnswer(r) && hasActivePill(r)));

  // A scan that lands while the table is on screen updates values in place
  // rather than reshuffling rows under the pointer: the order shown before it
  // holds until the user re-sorts, sorts a column or filters. Rows new to the
  // table join at the end in their sorted order.
  const keyOf = (r: Row): string => r.key ?? r.slug;
  let heldOrder = $state<string[] | null>(null);
  let shownKeys: string[] = [];
  let seenDeltas = untrack(() => deltas);
  $effect.pre(() => {
    const next = deltas;
    untrack(() => {
      if (next === seenDeltas) return;
      seenDeltas = next;
      if (shownKeys.length) heldOrder = shownKeys;
    });
  });
  let sorted = $derived.by(() => {
    if (!heldOrder) return filtered;
    const rank = new Map(heldOrder.map((k, i) => [k, i]));
    return [...filtered].sort((a, b) => (rank.get(keyOf(a)) ?? Infinity) - (rank.get(keyOf(b)) ?? Infinity));
  });
  let orderHeld = $derived(heldOrder != null && sorted.some((r, i) => keyOf(r) !== keyOf(filtered[i])));
  $effect(() => { shownKeys = sorted.map(keyOf); });
  function resort(): void { heldOrder = null; }

  // Push the rows on screen up so the parent's List CTA can act on them.
  // filterActive distinguishes "user narrowed the table" from the default
  // full view.
  let filterActive = $derived(filter.trim() !== '' || activePills.size > 0 || adviceFilter !== 'any');
  $effect(() => { onfiltered?.(sorted, filterActive); });

  // Pagination - clamps current page when sorted/pageSize change so the
  // user does not end up on an empty trailing page after filtering.
  let maxPage = $derived(Math.max(0, Math.ceil(sorted.length / pageSize) - 1));
  let currentPage = $derived(Math.min(page, maxPage));
  let pageStart = $derived(currentPage * pageSize);
  let pageEnd = $derived(Math.min(pageStart + pageSize, sorted.length));
  let paged = $derived(sorted.slice(pageStart, pageEnd));
  // An Avg that is the 90-day median carries an asterisk the footnote explains.
  let medianOnPage = $derived(shownColumns.some((c) => c.key === 'avg_price') && paged.some((r) => avgIsMedian(r.avg_price, r.volume_48h)));

  let rowsElement = $state<HTMLElement>();
  const glide = rowGlide();
  $effect.pre(() => { void paged; untrack(() => glide.before(rowsElement)); });
  $effect(() => { void paged; untrack(() => glide.after(rowsElement)); });

  function setPage(p: number): void {
    page = Math.max(0, Math.min(p, maxPage));
  }

  function fmt(v: unknown, key: string): string {
    if (v === null || v === undefined) return '-';
    if (typeof v === 'number') {
      if (key === 'ratio') return v.toFixed(2);
      if (key === 'plat_per_100d') return v.toFixed(1);
      if (key === 'avg_price' || key === 'potential_plat' || key === 'raw_value') return plat(v);
      if (key === 'sell_score') return v.toFixed(0);
      return v.toLocaleString(formatLocale());
    }
    return String(v);
  }
</script>

{#snippet colgroup()}
  <colgroup>
    {#each shownColumns as col (col.key)}
      <col style={col.width ? `width:${widthAt(col, fitAt)}rem` : undefined} />
    {/each}
  </colgroup>
{/snippet}

<!-- Where a ranked row's held-back copies are equipped, so nobody has to search
     the arsenal to trust "in use". A long list shows its first names and a
     count; Show all opens it in place. -->
{#snippet usedByLine(r: Row, usedBy: UsedBy, rowKey: string)}
  {const names = $derived(loadoutNames(usedBy))}
  {const open = $derived(!!openUsedBy[rowKey])}
  {const shortened = $derived(names.length > USED_BY_CAP && !open)}
  <span class="set-parts used-by">
    {#if names.length}{t('table.usedBy', { names: listNames(shortened ? [...names.slice(0, USED_BY_CAP - 1), t('table.usedByMore', { count: names.length - USED_BY_CAP + 1 })] : names) })}{/if}{#if names.length && usedBy.unplaced}{' · '}{/if}{#if usedBy.unplaced}{t('table.unplaced', { count: usedBy.unplaced })}{/if}
    {#if names.length > USED_BY_CAP}
      <button
        type="button"
        class="used-by-toggle"
        aria-expanded={open}
        aria-label={open ? undefined : t('table.usedByAllLabel', { item: r.name || r.slug })}
        onclick={() => (openUsedBy[rowKey] = !open)}
      >{open ? t('table.usedByFewer') : t('table.usedByAll')}</button>
    {/if}
  </span>
{/snippet}

<!-- One cell renderer for data rows AND pick rows, so the two tables can never
     disagree about what a column shows. -->
{#snippet verdictTag(advice: RowAdvice)}
  {#if advice.verdict}
    <span class="tag {advice.verdict === 'sell' ? 'advice-sell_now' : 'wait'}" title={advice.title}>{t(VERDICT_LABEL[advice.verdict])}<span class="sr-only">: {advice.why}</span></span>
  {:else if advice.note}
    <span class="tag {advice.note}" title={advice.title}>{t(NOTE_LABEL[advice.note])}<span class="sr-only">: {advice.why}</span></span>
  {/if}
{/snippet}

{#snippet cell(r: Row, col: ColumnDef, d: number, verdictBesideName = false, slowBesideName = false)}
  {#if col.key === 'usage'}
    <!-- Usage share + liquidity read. Sits beside price because its only job
         is to separate two rows that look identical on price and spread. -->
    {#if r.demand}<DemandCell demand={r.demand} />{:else}<Missing reason={t('table.noUsage')} />{/if}
  {:else if col.key === 'name'}
    {const badges = $derived(rowBadges(r, slowBesideName))}
    {const besideName = $derived(verdictBesideName || r.set ? rowAdvice(r) : null)}
    {const cap = $derived(besideName ? BADGE_CAP - 1 : BADGE_CAP)}
    {const rowKey = $derived(r.key ?? r.slug)}
    <span class="name-clip">
      <ItemArt slug={r.slug} name={r.name || r.slug} />
      <span class="name-text">
        <a
          href={wfmItemUrl(r.slug)}
          target="_blank"
          rel="noopener noreferrer"
          >{r.name || r.slug}</a
        >{#if tierText(r.rank, r.variant)}<span class="muted">{' · '}{tierText(r.rank, r.variant)}</span>{/if}
        {#if besideName}{@render verdictTag(besideName)}{/if}
        {#each badges.slice(0, cap) as b}
          <span class="tag {b.cls}" title={b.title}>{b.label}</span>
        {/each}
        {#if badges.length > cap}
          {const hiddenCount = $derived(badges.length - cap)}
          <button
            type="button"
            class="tag badge-overflow-btn"
            onclick={(e) => toggleBadgeOverflow(rowKey, e, badges.slice(cap), t('table.moreBadges', { count: hiddenCount, item: r.name || r.slug }))}
            aria-expanded={openBadgeOverflow === rowKey}
            aria-controls={openBadgeOverflow === rowKey ? badgePopoverId : undefined}
            aria-label={t('table.moreBadges', { count: hiddenCount, item: r.name || r.slug })}
          >+{hiddenCount}</button>
        {/if}
        {#if r.set}<span class="set-parts">{r.set.parts}</span>{/if}
        {#if r.breaks_set}<span class="set-parts">{t('table.breaksSet', { count: r.breaks_set })}{#if onlistpart && offeredCopies(r) === 0}{' · '}<button type="button" class="used-by-toggle" aria-label={t('sell.listItem', { item: r.name || r.slug })} onclick={() => onlistpart(r)}>{t('sell.list')}</button>{/if}</span>{/if}
        {#if r.in_use && r.used_by}{@render usedByLine(r, r.used_by, rowKey)}{/if}
      </span>
    </span>
  {:else if col.key === 'owned'}
    {fmt(r.owned, col.key)}
    {#if quantityStatus}
      {const quantity = $derived(rowQuantity(r, allocation))}
      {const sellText = $derived(quantity?.estimated == null ? null : estimatedGuidance ? t('table.sellEstimated', { count: quantity.estimated }) : quantity.available ?? null)}
      {const keepText = $derived(quantity?.protected == null ? t('table.keepUnknown') : r.in_use != null ? rankedHeld(r.in_use, quantity.protected) : t('table.keep', { count: quantity.protected }))}
      <!-- Only the sell count on the row: with the keep count too it wrapped
           the row or was cut off. The full wording is the label. -->
      <span class="quantity-note" aria-label={t('table.sellLabel', { sell: sellText ?? t('table.sellUnavailable'), keep: keepText })} title={t('table.sellTitle', { sell: sellText ?? t('table.sellUnavailable'), keep: keepText })}>{t('table.sellNote', { sell: sellText == null ? '-' : estimatedGuidance ? `~${quantity?.estimated}` : sellText })}</span>
    {:else if r.in_use}
      <span class="kept-note">(<span title={inUseNoteTitle(r.in_use, r.used_by)}>{t('table.inUse', { count: r.in_use })}</span>)</span>
    {:else if r.sellable < r.owned}
      {const bd = $derived(ownedBreakdown(r.owned, r.sellable, r.leveled))}
      <span class="kept-note">({#if bd.leveledPart > 0}<span class="leveled-note" title={leveledNoteTitle()}>{t('table.leveled', { count: bd.leveledPart })}</span>{/if}{#if bd.leveledPart > 0 && bd.keptPart > 0}{' · '}{/if}{#if bd.keptPart > 0}<span title={keptNoteTitle(bd.keptPart)}>{t('table.kept', { count: bd.keptPart })}</span>{/if})</span>
    {/if}
    {#if listedFor?.(r)}<span class="quantity-note listed">{t('table.listedCount', { count: listedFor(r) ?? '' })}</span>{/if}
  {:else if col.key === 'delta'}
    {#if d > 0}
      <span class="delta up">▲+{d}</span>
    {:else if d < 0}
      <span class="delta down">▼{Math.abs(d)}</span>
    {:else}
      <span class="delta zero">·</span>
    {/if}
  {:else if col.key === 'low_sell' && r.set}
    {#if r.low_sell > 0}{fmt(r.low_sell, col.key)}{:else}<Missing reason={t('table.noAsk')} />{/if}
    <span class="set-sub" title={t('table.set.partsTitle')}>{t('table.set.partsAsk', { plat: plat(r.set.partsPrice) })}</span>
  {:else if col.key === 'low_sell' && !(r.low_sell > 0)}
    <Missing reason={t('table.noAsk')} />
  {:else if (col.key === 'sell_score' || col.key === 'potential_plat' || col.key === 'raw_value') && r.quantity_unknown}
    <Missing reason={t('table.sellUnknown')} />
  {:else if col.key === 'top_buy' && !(r.top_buy > 0)}
    <Missing reason={t('table.noBid')} />
  {:else if col.key === 'advice' && r.set}
    <span class={['tag set-verdict', { 'set-wins': r.set.setWins }]} title={setVerdictTitle(r.set)}>{r.set.setWins ? t('table.set.set') : t('table.set.parts')}</span>
    {#if Math.round(Math.abs(r.set.gap))}<span class="set-sub">{t('table.set.gap', { plat: Math.round(Math.abs(r.set.gap)) })}</span>{/if}
  {:else if col.key === 'advice' && usedUpInSets(r)}
    <span class="tag set-verdict" title={t('table.set.inSetTitle', { count: r.in_sets ?? 0 })}>{t('table.set.inSet')}</span>
  {:else if col.key === 'advice'}
    {const advice = $derived(rowAdvice(r))}
    {#if advice}
      <span class={['advice', { tight: fitAt > 0 }]} title={advice.title}>
        {#if advice.verdict}
          <span class="verdict {advice.verdict}">{t(VERDICT_LABEL[advice.verdict])}</span>
        {:else if adviceShort && advice.note}
          <span class="why">{t(NOTE_LABEL[advice.note])}</span>
        {/if}
        {#if adviceShort}
          <span class="sr-only">{advice.why}{#if advice.overruled}{' · '}{advice.overruled}{/if}</span>
        {:else}
          {#if advice.why}<span class="why">{advice.why}</span>{/if}
          {#if advice.overruled}<span class="why">{advice.overruled}</span>{/if}
        {/if}
      </span>
    {/if}
  {:else if col.key === 'ducats'}
    {#if r.ducats != null}
      {r.ducats}
      {#if r.plat_per_100d != null && r.plat_per_100d <= DUCAT_DEAL_PLAT_PER_100D && !(r.breaks_set && offeredCopies(r) === 0)}
        <span class="ducat-badge" title={t('table.dealTitle')}>{t('table.deal')}</span>
      {/if}
    {:else}
      <Missing reason={t('table.noDucats')} />
    {/if}
  {:else if col.key === 'plat_per_100d'}
    {#if r.plat_per_100d != null}
      {fmt(r.plat_per_100d, col.key)}
    {:else}
      <!-- With ducats but no price there is nothing to divide, not a refusal. -->
      <Missing reason={r.ducats != null ? t('table.noAsk') : t('table.noDucats')} />
    {/if}
  {:else if col.key === 'potential_plat'}
    {#if r.potential_plat > 0}
      {fmt(r.potential_plat, col.key)}
      {#if r.clearing_price !== r.low_sell}
        <span class="ask-avg" title={t('table.clearingTitle')}>@{r.clearing_price.toLocaleString(formatLocale(), { maximumFractionDigits: r.clearing_price < 100 ? 1 : 0 })}</span>
      {/if}
    {:else if r.sellable > 0}
      <Missing reason={t('table.noAsk')} />
    {:else}
      {fmt(0, col.key)}
    {/if}
  {:else if col.key === 'raw_value'}
    {#if r.raw_value > 0}
      {fmt(r.raw_value, col.key)}
      {#if r.low5_avg > 0}
        <span class="ask-avg" title={t('table.askAvgTitle')}>@{fmt(r.low5_avg, 'plat_per_100d')}</span>
      {/if}
    {:else if !(r.low5_avg > 0) && !(r.avg_price > 0)}
      <Missing reason={t('table.noAsk')} />
    {:else}
      {fmt(0, col.key)}
    {/if}
  {:else if col.key === 'volume_48h'}
    {fmt(r.volume_48h, col.key)} <SlowToSell volume={r.volume_48h} />
  {:else if col.key === 'avg_price'}
    <AvgPrice avg={r.avg_price} vol={r.volume_48h} />
  {:else if col.key === 'medians_7d'}
    {#if hasSparkline(r.medians_7d)}
      <Sparkline class="sparkline" series={r.medians_7d} baseline={r.median_90d}
        title={r.median_90d != null ? t('table.sparkTitleBaseline', { values: r.medians_7d.join(', '), median: r.median_90d }) : t('table.sparkTitle', { values: r.medians_7d.join(', ') })} />
    {:else}
      <Missing reason={t('table.noHistory')} />
    {/if}
  {:else if col.key === 'delta_90d_pct'}
    {#if r.delta_90d_pct == null}
      <Missing reason={t('table.noHistory')} />
    {:else if r.delta_90d_pct >= 1}
      <span class="trend up" title={t('table.trendUpTitle', { pct: r.delta_90d_pct.toFixed(0) })}>▲{r.delta_90d_pct.toFixed(0)}%</span>
    {:else if r.delta_90d_pct <= -1}
      <span class="trend down" title={t('table.trendDownTitle', { pct: Math.abs(r.delta_90d_pct).toFixed(0) })}>▼{Math.abs(r.delta_90d_pct).toFixed(0)}%</span>
    {:else}
      <span class="trend flat" title={t('table.trendFlatTitle')}>·</span>
    {/if}
  {:else}
    {fmt((r as unknown as Record<string, unknown>)[col.key], col.key)}
  {/if}
{/snippet}

{#snippet nameFilter()}
  <span class="shimmer-field" {@attach shimmer(() => ({ mode: filterFocused ? 'live' : 'idle', pulse: filterPulse }))}>
    <input
      id="inventory-name-filter"
      type="text"
      class="name-filter"
      placeholder={keyboard.enabled ? t('table.filterByNameKey', { key: keyboard.search }) : t('table.filterByName')}
      {@attach searchShortcut(() => filterPulse += 1)}
      aria-label={t('table.filterByNameLabel')}
      bind:value={filterDraft}

      oninput={typeFilter}
      onkeydown={(event) => {
        // Enter goes from the filter to the rows it found.
        if (event.key !== 'Enter' || event.isComposing) return;
        const region = event.currentTarget.closest('.sell-table, section, .wrap')?.querySelector<HTMLElement>('[role="region"]') ?? document.querySelector<HTMLElement>('main.workspace [role="region"]:last-of-type');
        if (region) { event.preventDefault(); region.focus(); }
      }}
      onfocus={() => (filterFocused = true)}
      onblur={() => (filterFocused = false)}
    />
  </span>
{/snippet}

{#if picksPending && !picks}
  <!-- The real picks table with placeholder cells, so its height matches the
       rows that replace it to the pixel. -->
  <section class="wrap picks" aria-label={t('table.topPicks')}>
    <div class="rail picks-head" {@attach awaitData('.picks')}><h3 class="pending-title">{t('table.topPicks')}</h3><span class="exp" role="status">{t('table.calculating')}</span></div>
    <div class="scroll" aria-hidden="true">
    <table class="picks-table pending">
      <colgroup><col style="width:28%" /><col style="width:7rem" /><col style="width:5.75rem" /><col style="width:4.5rem" /><col style="width:5.5rem" /><col /></colgroup>
      <thead><tr><th class="left">{t('table.col.name')}</th><th class="left"></th><th class="right">{t('table.col.low_sell')}</th><th class="left" data-drop="1">{t('table.col.medians_7d')}</th><th class="right" data-drop="2">{t('table.col.volume_48h')}</th><th class="left">{t('table.whyListNow')}</th></tr></thead>
      <tbody>
        {#each { length: 3 } as _, i (i)}
          <tr class="pick"><td class="left col-name"><span class="ph"></span></td><td class="left pick-act"><span class="ph btn-ph"></span></td><td class="right"><span class="ph short"></span></td><td class="left"><span class="ph short"></span></td><td class="right"><span class="ph short"></span></td><td class="left reason"><span class="ph-line"><span class="ph"></span></span></td></tr>
        {/each}
      </tbody>
    </table>
    </div>
  </section>
{:else if picks}
  <section class="wrap picks" aria-label={t('table.topPicks')}>
    <div class="rail picks-head">
      <div class="picks-lines">{@render picksHead?.()}</div>
      <button
        type="button"
        class="rail-toggle"
        aria-expanded={picksOpen}
        onclick={() => (picksOpen = !picksOpen)}
      >{picksOpen ? t('table.hide') : t('table.show')}</button>
    </div>
    {#if picksOpen}
      {#if picks.length > 0}
        <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => t('table.topPicksTable'))}>
        <table class="picks-table">
          <colgroup><col style="width:28%" /><col style="width:7rem" /><col style="width:5.75rem" /><col style="width:4.5rem" /><col style="width:5.5rem" /><col /></colgroup>
          <thead><tr><th class="left">{t('table.col.name')}</th><th class="left"><span class="sr-only">{t('table.actions')}</span></th><th class="right">{t('table.col.low_sell')}</th><th class="left" data-drop="1">{t('table.col.medians_7d')}</th><th class="right" data-drop="2">{t('table.col.volume_48h')}</th><th class="left">{t('table.whyListNow')}</th></tr></thead>
          <tbody>
            {#each picks as p, i (p.key ?? p.slug)}
              {#if i === picksCut && picksCutRow}
                <tr class="pick-cut"><td colspan="6">{@render picksCutRow()}</td></tr>
              {/if}
              <tr class={['pick', { receipt: pickReceipt?.(p), later: picksCut != null && i >= picksCut }]} data-report-item={p.slug} data-report-name={p.name || p.slug}>
                <td class="left col-name">
                  <span class="pick-rank">{i + 1}</span>
                  {@render cell(p, columns[0], rowDelta(p))}
                </td>
                <td class="left pick-act">{@render pickActions?.(p)}</td>
                <td class="right col-low_sell">{#if p.low_sell > 0}{fmt(p.low_sell, 'low_sell')}{:else}<Missing reason={t('table.noAsk')} />{/if}</td>
                <td class="left col-medians_7d">{@render cell(p, trendColumn, rowDelta(p))}</td>
                <td class="right">{fmt(p.volume_48h, 'volume_48h')}</td>
                <td class="left reason">{@render pickReason?.(p)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        </div>
      {:else}
        <div class="picks-none">{@render picksEmpty?.()}</div>
      {/if}
    {/if}
  </section>
{/if}

<div class="wrap results" {@attach holdPlace('.scope-row, .narrow-row')}>
  {#if scope}
    <div class="bar raised scope-row">
      {@render scope()}
      {@render nameFilter()}
      {@render filters?.()}
    </div>
  {/if}
  <div class="bar narrow-row">
    {#if !scope}{@render nameFilter()}{/if}
    {@render categories?.()}
    {@render narrow?.()}
    <div class="pill-filters">
      {#if hasAnswers}
        <span class={['advice-filter', { on: adviceFilter !== 'any' }]}>
          <span id="{uid}-advice">{t('table.col.advice')}</span>
          <Select labelledby="{uid}-advice" value={adviceFilter} options={adviceOptions} onchange={setAdviceFilter} />
        </span>
      {/if}
      {#each PILL_DEFS as p (p.key)}
        {const n = $derived(pillCounts.get(p.key) ?? 0)}
        {#if n > 0 || activePills.has(p.key)}
          <button
            type="button"
            class={['tag pill-chip', p.cls, { on: activePills.has(p.key) }]}
            aria-pressed={activePills.has(p.key)}
            onclick={(e) => togglePill(p.key, e.currentTarget)}
            title={t(activePills.has(p.key) ? 'table.pillStop' : 'table.pillShow', { what: t(p.what, { volume: LIQUID_VOL }) })}
          >{t(p.label)} <span class="pill-n">{n}</span></button>
        {/if}
      {/each}
    </div>
  </div>
  <div class="bar result-actions">
    <div class="count" title={t('table.sortedBy', { column: columns.find((c) => c.key === sortKey)?.label ?? '', direction: t(sortDir === -1 ? 'table.descending' : 'table.ascending') })}>
      <Rich text={t('table.rowCount', { count: sorted.length })} /> ·
      <b>{columns.find((c) => c.key === sortKey)?.label}</b>
      {sortDir === -1 ? '↓' : '↑'}
      {#if sorted.length > pageSize}· {(pageStart + 1).toLocaleString(formatLocale())}–{pageEnd.toLocaleString(formatLocale())}{/if}
    </div>
    {#if orderHeld}
      <span class="held" role="status">{t('table.orderChanged')} <button type="button" class="btn xs" onclick={resort}>{t('table.resort')}</button></span>
    {/if}
    {#if columns.some((c) => c.key === 'sell_score')}
      <span class="formula">{t('table.formula')}</span>
    {/if}
    <ColumnGuide entries={guideEntries} />
    {#if oncolumnschange}
      <div class="col-chooser">
        <button type="button" class="btn" aria-expanded={columnsOpen} aria-controls="col-chooser-panel" onclick={() => (columnsOpen = !columnsOpen)}>{t('table.columns')}</button>
        {#if columnsOpen}
          <div id="col-chooser-panel" class="col-panel" {@attach (panel) => panel.scrollIntoView({ block: 'nearest' })} role="group" aria-label={t('table.visibleColumns')}>
            {#each choosableColumns as c (c.key)}
              <label><input type="checkbox" checked={columns.some((col) => col.key === c.key)} onchange={(e) => toggleColumn(c.key, e.currentTarget.checked)} /> {c.label}</label>
            {/each}
            <button type="button" class="btn xs" disabled={!columnsCustomized} onclick={() => oncolumnschange?.(null)}>{t('table.resetToPreset')}</button>
          </div>
        {/if}
      </div>
    {/if}
    {#if display}
      <div class="ui-segmented density-seg" role="group" aria-label={t('table.itemLists')} {@attach roving()}>
        <button type="button" aria-pressed={display.value === 'visual'} onclick={() => display.set('visual')} title={t('table.visualTitle')}>{t('table.visual')}</button>
        <button type="button" aria-pressed={display.value === 'compact'} onclick={() => display.set('compact')}>{t('table.compact')}</button>
      </div>
    {/if}
    {@render cta?.()}
  </div>

  {#if results.length === 0 && empty}
    <div class="empty-slot">{@render empty()}</div>
  {:else}
  <div class="scroll" {@attach tableNavigation(() => t('table.inventoryTable'))} {@attach watchPaneWidth((width) => (paneWidth = width))} {@attach columnCursor} data-fit={fitAt} data-fit-note={fittedNote}>
  <table class="fit-planned" style="min-width:{floorRem}rem">
    {@render colgroup()}
    <thead>
      <tr>
        {#each shownColumns as col (col.key)}
          <th
            class={[col.align, { active: sortKey === col.key, nosort: col.noSort }]}
            data-group={col.group ? '' : undefined}
            data-key={sortKey === col.key ? '' : undefined}
            title={helpText(col.key)}
            aria-sort={col.noSort ? undefined : sortKey === col.key ? (sortDir === -1 ? 'descending' : 'ascending') : 'none'}
          >
            {#if col.noSort}
              {col.label}
            {:else}
              <button type="button" class="sort" onclick={() => setSort(col.key)}>
                {col.label}{#if sortKey === col.key}<span class="arrow" aria-hidden="true">{sortDir === -1 ? '↓' : '↑'}</span>{/if}
              </button>
            {/if}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody bind:this={rowsElement}>
      {#each paged as r (r.key ?? r.slug)}
        {const d = $derived(rowDelta(r))}
        <tr class={{ 'row-dim': r.sellable <= 0 }} data-report-item={r.slug} data-report-name={r.name || r.slug}>
          {#each shownColumns as col (col.key)}
            <td class="{col.align} col-{col.key}" data-group={col.group ? '' : undefined} data-key={sortKey === col.key ? '' : undefined}>{@render cell(r, col, d, adviceBesideName, slowBesideName)}</td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
  </div>
  {#if medianOnPage}<p class="table-note"><span aria-hidden="true">*</span> {t('market.medianAvg')}</p>{/if}
  {/if}

  {#if sorted.length === 0 && filterActive}
    <div class="no-match">
      {t('table.noMatch')}
      <button
        type="button"
        class="no-match-clear"
        onclick={() => { filterDraft = ''; applyFilter(''); activePills = new Set(); setAdviceFilter('any'); }}
      >{t('table.clearFilters')}</button>
    </div>
  {/if}

  {#if sorted.length > pageSize}
    <div class="pager">
      <div class="muted">
        {t('table.showing', { from: pageStart + 1, to: pageEnd, total: sorted.length })}
      </div>
      <div class="pager-controls">
        <button
          class="page-btn"
          onclick={() => setPage(currentPage - 1)}
          disabled={currentPage === 0}
        >{t('table.prev')}</button>
        <span class="muted">
          {currentPage + 1} / {maxPage + 1}
        </span>
        <button
          class="page-btn"
          onclick={() => setPage(currentPage + 1)}
          disabled={currentPage >= maxPage}
        >{t('table.next')}</button>
        <span class="pager-spacer"></span>
        <div class="ui-segmented pagesize-seg" role="group" aria-label={t('table.rowsPerPage')} {@attach roving()}>
          {#each [20, 40, 60, 80, 100] as n}
            <button
              type="button"
              aria-pressed={pageSize === n}
              onclick={() => (pageSize = n)}
            >{n}</button>
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>
{#if openBadges}
  {#key openBadges}
    <span class="badge-overflow-popover" id={badgePopoverId} role="group" aria-label={openBadges.label} {@attach fromAction(besideTrigger)}>
      {#each openBadges.badges as b}
        <span class="tag {b.cls}" title={b.title}>{b.label}</span>
      {/each}
    </span>
  {/key}
{/if}

<style>
  .wrap {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
  }
  /* Item and reason share what is left; below 40rem the panel scrolls, with
     List still in view beside the item. */
  .picks-table { min-width: 40rem; }
  .picks-table td.reason { white-space: normal; }
  .picks-table tr.pick-cut td { padding: var(--s1) var(--inset); border-top: 1px solid var(--border); background: var(--panel-2); font-size: var(--text-caption); white-space: normal; }
  .picks-table tr.later { color: var(--muted); }
  .picks-table tr.later :global(.sparkline) { color: var(--muted); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .picks-table th, .picks-table td { padding-block: var(--s1); }
  .wrap.picks { overflow: hidden; }
  /* Horizontal scroll lives on the table's own scroller, not the panel, so
     the control rows' popovers (Filters, badge chips) can escape the panel.
     Below the table's min-width the user scrolls sideways rather than having
     the Item column squeezed to nothing. */
  .scroll {
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: thin;
    scrollbar-color: var(--border) transparent;
  }
  .scroll::-webkit-scrollbar { height: 9px; }
  .scroll::-webkit-scrollbar-track { background: transparent; }
  .scroll::-webkit-scrollbar-thumb { background: var(--border); border-radius: var(--radius-ctl); }
  .scroll::-webkit-scrollbar-thumb:hover { background: var(--muted); }

  .rail, .bar {
    display: flex;
    align-items: center;
    gap: var(--s2);
    padding: 0 var(--inset);
    white-space: nowrap;
  }
  .rail {
    min-height: var(--rail);
    flex-wrap: wrap;
    white-space: normal;
    padding-top: var(--s2);
    padding-bottom: var(--s2);
    background: var(--panel-2);
    border-bottom: 1px solid var(--border);
    font-size: var(--text-caption);
  }
  .rail .grow, .bar .grow { flex: 1 1 0; min-width: 0; }
  .rail-toggle {
    font: inherit;
    font-size: var(--text-caption);
    color: var(--muted);
    background: transparent;
    border: none;
    padding: 0 var(--s1);
    height: var(--ctl-xs);
    cursor: pointer;
  }
  .picks-lines { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2); flex: 1 1 0; min-width: 0; }
  .picks-head:has(> .picks-lines) { flex-wrap: nowrap; }
  .picks-lines + .rail-toggle { align-self: flex-start; flex: none; }
  .rail-toggle:hover { color: var(--accent); background: transparent; }
  .picks-none { padding: var(--s2) var(--inset); font-size: var(--text-control); color: var(--muted); }
  .empty-slot { padding: var(--s3) var(--inset); }
  /* Control rows: 40px, on the ladder; row A may wrap when an inventory carries
     many type chips (min-height, not height), row B keeps to one line. */
  .bar {
    min-height: var(--bar);
    padding-top: var(--s1);
    padding-bottom: var(--s1);
    border-bottom: 1px solid var(--border);
    flex-wrap: wrap;
    row-gap: var(--s1);
  }
  .bar.raised { background: var(--panel-2); border-bottom: 1px var(--rule) var(--hairline); }
  .name-filter {
    height: var(--ctl);
    width: 14rem;
    padding: 0 var(--s3);
    font-size: var(--text-control);
  }
  /* Missing quantities are unavailable, not errors. */
  .quantity-note { font: var(--text-caption)/var(--leading-control) var(--font-body); color: var(--muted); white-space: nowrap; }
  .formula { color: var(--muted); font-size: var(--text-caption); white-space: normal; }
  .col-owned { white-space: normal; }
  .quantity-note.listed { color: var(--fg); }
  .pending-title { margin: 0; }
  /* Placeholder cells: static hairline bars at the real row height, no shimmer. */
  .picks-table.pending .ph { display: inline-block; vertical-align: middle; width: 60%; height: 0.45rem; background: var(--hairline); }
  .picks-table.pending .ph.short { width: 2rem; }
  /* Mirrors the reason cell's own minimum height (SellPane's .rs). */
  .picks-table.pending .ph-line { display: flex; align-items: center; min-height: var(--row); }
  .picks-table.pending .ph.btn-ph { width: 2.75rem; height: var(--ctl-xs); background: transparent; border: 1px dotted var(--hairline); }
  .held { color: var(--fg); font-size: var(--text-caption); white-space: nowrap; }
  .held .btn { margin-left: var(--s1); }
  tr.pick.receipt td { background: var(--panel-2); }
  .count { color: var(--muted); font-size: var(--text-caption); white-space: nowrap; }
  .count b { color: var(--fg); font-weight: 600; }
  /* Pill-filter chips reuse the badge palette (.tag.vaulted etc.) so the chip
     and the in-row pill it filters on read as the same object. */
  .pill-filters {
    display: flex;
    gap: var(--s2);
    flex-wrap: wrap;
    align-items: center;
  }
  td.col-volume_48h:has(:global(.slow)) { line-height: 1rem; }
  .advice-filter { display: inline-flex; align-items: center; gap: var(--s2); color: var(--muted); font-size: var(--text-control); }
  /* Level with the chips beside it. */
  .advice-filter :global(.ui-select) { min-height: var(--ctl); padding-block: 0; }
  .advice-filter.on { color: var(--fg); font-weight: 600; }
  .pill-chip {
    margin-inline-start: 0;
    cursor: pointer;
    background: transparent;
    height: var(--ctl);
    display: inline-flex;
    align-items: center;
    /* Flex drops the space between label and count, so the gap carries it. */
    gap: var(--s1);
    /* Filter chips share .tag's outline voice; inactive chips dim their
       outline so the active one reads by border weight, not by a fill. */
    border-color: color-mix(in srgb, currentColor 45%, transparent);
    transition: background 120ms ease, border-color 120ms ease;
  }
  .pill-chip:hover { border-color: currentColor; }
  .pill-chip.on {
    border-color: currentColor;
    background: var(--panel-2);
  }
  /* Counts keep the chip's full colour: dimming them with opacity dropped
     them to about 2.8:1. */
  .pill-n {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
  }

  /* `min-width` is set inline from `floorRem`, not here: presets with few
     columns don't need the full-width floor, and a static value in this rule
     handed every one of them the sixteen-column view's. */
  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
    font-variant-numeric: tabular-nums;
  }
  th, td {
    padding: 0 var(--cell);
    text-align: left;
    white-space: nowrap;
  }
  th:first-child, td:first-child { padding-left: var(--inset); }
  th:last-child, td:last-child { padding-right: var(--inset); }
  /* Rows are fixed 32px boxes (36 in the Visual display); the head is 28. */
  td {
    height: var(--row);
    border-bottom: 1px var(--rule) var(--hairline);
    font-size: var(--text-control);
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global(html[data-density='visual']) td { height: var(--row-cf); }
  tbody tr:last-child td { border-bottom: none; }
  /* Numeric columns render in tabular monospace so digits lock to a grid a
     trader can scan down, not just read left-to-right. Item/badges/trend
     stay on the body sans stack. */
  td.right {
    font-family: var(--font-mono);
  }
  th {
    height: var(--head);
    background: var(--panel-2);
    border-bottom: 1px solid var(--border);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--muted);
    white-space: nowrap;
    user-select: none;
    position: sticky;
    top: 0;
    z-index: 2;
  }
  /* Keep the full item identity readable even at the column's width floor. */
  td.col-name { position: relative; color: var(--fg); font-weight: 500; overflow: visible; }
  .name-clip { display: block; white-space: normal; overflow-wrap: anywhere; padding-block: var(--s1); }
  /* With a picture, the name and its tags wrap beside it, never under it. */
  :global(html[data-density='visual']) .name-clip { display: flex; align-items: center; }
  .name-text { min-width: 0; }
  .pick-rank {
    float: left;
    width: 1rem;
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    line-height: var(--row);
    color: var(--muted);
  }
  tr.pick td.col-name a { font-weight: 600; }
  td.reason { font-family: inherit; overflow: hidden; }
  th:hover { background: var(--hover); }
  th.right, td.right { text-align: right; }
  th.active { color: var(--accent); }
  /* The header's own type, as a real button so sorting is keyboard reachable;
     the whole cell height is its target. */
  th button.sort {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: var(--s1);
    width: 100%;
    min-height: var(--ctl-xs);
    cursor: pointer;
    font: inherit;
    letter-spacing: inherit;
    text-transform: inherit;
    color: inherit;
  }
  th.right button.sort { justify-content: flex-end; }
  th button.sort:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  tbody tr:hover td { background: var(--panel-2); }
  /* The price a row is about is ink 600; the sort key is ink 500; context
     numbers stay muted. */
  td.col-low_sell { color: var(--fg); font-weight: 600; }
  td.col-sell_score { color: var(--fg); font-weight: 500; }
  /* Rows with nothing left to sell (leveled gear ate the stack, or the keep
     reserve did) stay visible but recede; a muted token rather than opacity
     keeps their text at WCAG AA contrast. */
  tbody tr.row-dim td { color: var(--muted); }
  tbody tr.row-dim td.col-name, tbody tr.row-dim td.col-sell_score, tbody tr.row-dim td.col-low_sell { color: var(--muted); font-weight: 400; }
  td a { color: var(--fg); text-decoration: none; }
  td a:hover { color: var(--accent); text-decoration: underline; }
  .arrow { color: var(--accent); }
  .delta { font-weight: 500; }
  .delta:is(.up, .down) { color: var(--fg); }
  .delta.zero { color: var(--muted); }

  /* Owned column: a "(N kept)" / "(N leveled)" suffix only appears once
     something actually holds copies back, so the column looks unchanged
     for the feature-off (default, no leveled gear) case. */
  .kept-note {
    margin-left: var(--s1);
    font-size: var(--text-caption);
    color: var(--muted);
  }
  /* Leveled gear cannot be traded at all (a game rule, not a preference like
     Copies of every item), so it reads in ink above the muted kept count. */
  .leveled-note {
    color: var(--fg);
  }

  th.nosort { cursor: default; }
  th.nosort:hover { background: var(--panel-2); }
  .trend {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    font-weight: 500;
  }
  .trend:is(.up, .down) { color: var(--fg); }
  .trend.flat { color: var(--muted); }

  .ask-avg {
    margin-left: var(--s1);
    font-size: var(--text-caption);
    font-family: var(--font-mono);
    color: var(--accent);
  }

  /* A quiet "deal" badge rather than a row-level highlight, which would
     compete with sell_score sorting. The column name says ducats. */
  .ducat-badge {
    display: inline-block;
    margin-left: var(--s1);
    padding: 0 var(--s1);
    font-size: var(--text-caption);
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    border: 1px solid currentColor;
    color: var(--fg);
    border-radius: var(--radius-tag);
    font-family: var(--font-mono);
    vertical-align: middle;
  }


  .no-match {
    padding: var(--s4) var(--inset);
    font-size: var(--text-control);
    color: var(--muted);
    text-align: center;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: var(--s2);
    flex-wrap: wrap;
  }
  .no-match-clear {
    font: inherit;
    font-size: var(--text-caption);
    color: var(--accent);
    background: transparent;
    border: 1px solid color-mix(in srgb, var(--accent) 40%, var(--border));
    border-radius: var(--radius-ctl);
    padding: var(--s1) var(--s2);
    cursor: pointer;
  }
  .no-match-clear:hover { background: var(--panel-2); }

  .pager {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--s3);
    min-height: var(--bar);
    padding: var(--s1) var(--inset);
    border-top: 1px solid var(--border);
    flex-wrap: wrap;
  }
  .pager-controls {
    display: flex;
    align-items: center;
    gap: var(--s2);
    flex-wrap: wrap;
  }
  .pager-spacer { width: 8px; }
  .page-btn {
    background: var(--panel-2);
    border: 1px solid var(--border);
    color: var(--fg);
    font-size: var(--text-caption);
    padding: var(--s1) var(--s2);
    border-radius: var(--radius-ctl);
    cursor: pointer;
    transition: color 120ms ease, border-color 120ms ease, background 120ms ease;
  }
  .page-btn:hover:not(:disabled) {
    color: var(--accent);
    border-color: var(--accent);
  }
  .page-btn:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  /* "+N" badge overflow - reuses the header info-popover's click/click-
     outside interaction so a row carrying every possible badge doesn't
     crowd the item name past ~2 chips. */
  .badge-overflow-btn {
    cursor: pointer;
    background: transparent;
    color: var(--muted);
  }
  .badge-overflow-btn:hover { color: var(--accent); border-color: var(--accent); }
  .badge-overflow-popover {
    position: fixed;
    top: 0;
    left: 0;
    max-height: calc(100dvh - 2rem);
    overflow-y: auto;
    z-index: var(--layer-popover);
    display: flex;
    flex-wrap: wrap;
    gap: var(--s1);
    max-width: min(240px, calc(100vw - 2rem));
    padding: var(--s2);
    background: var(--panel);
    border: 1px solid var(--accent);
    border-radius: var(--radius-panel);
    box-shadow: var(--shadow-pop);
  }
  /* One answer per row: the verdict word, then its reason on quiet lines of
     its own. A price reason fits beside the verdict in the row's own height;
     a calendar cause may take a second line until the table starts to
     narrow. The full reasons and numbers are the title. */
  .advice { display: block; position: relative; cursor: help; }
  .name-text .tag { position: relative; }
  .verdict { display: block; font: 600 var(--text-control)/1rem var(--font-ui); color: var(--fg); }
  .verdict.sell { color: var(--good); }
  .verdict::before { content: ''; display: inline-block; width: 0.4375rem; height: 0.4375rem; margin-inline-end: var(--s1); background: currentColor; vertical-align: 0.0625rem; }
  .advice .why { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; white-space: normal; font: var(--text-caption)/1rem var(--font-body); color: var(--muted); }
  .advice.tight .why { -webkit-line-clamp: 1; line-clamp: 1; }
  /* A set row names the parts it is made of under its name, and prices them
     under the set's ask, both quiet: the set's own numbers lead. */
  .set-parts, .set-sub { display: block; color: var(--muted); font-size: var(--text-caption); font-weight: 400; }
  .used-by-toggle {
    min-block-size: var(--ctl-xs); padding: 0 0 0 var(--s1); border: 0; background: none;
    font: inherit; color: var(--muted); text-decoration: underline; cursor: pointer;
  }
  .used-by-toggle:hover { color: var(--fg); }
  .tag.set-verdict { margin-inline-start: 0; cursor: help; }
  .scope-row, .narrow-row, .result-actions { padding-block: var(--s2); gap: var(--s3); }
  .col-chooser { position: relative; }
  .col-panel {
    position: absolute; top: calc(100% + var(--s1)); right: 0; z-index: var(--layer-popover);
    display: grid; grid-template-columns: repeat(2, minmax(7.5rem, auto)); gap: var(--s1) var(--s4);
    padding: var(--s3); background: var(--panel-2); border: 1px solid var(--fg); box-shadow: var(--shadow-pop);
    font-size: var(--text-control); color: var(--fg); white-space: nowrap;
  }
  .col-panel label { display: flex; align-items: center; gap: var(--s2); min-height: var(--ctl-xs); cursor: pointer; }
  .col-panel .btn { grid-column: 1 / -1; justify-self: start; margin-top: var(--s1); }
</style>
