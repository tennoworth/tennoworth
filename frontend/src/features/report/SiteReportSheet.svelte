<script lang="ts">
  import { tick } from 'svelte';
  import type { OpenIssue, OpenReports, PrivateReport } from '../../contracts/desktop';
  import type { MessageKey } from '../../i18n/en';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { busy, roving } from '../../ui/keyboard-actions';
  import { alreadyReported, HANDLING_URL, issueLink, issueUrl, MAX_CONTACT, newReportRef, privateReport, reportCode, reportText, REPORT_TYPES, rowFacts, sendOutcome, type Fact, type IssueFields, type ReportItem, type ReportType, type SendOutcome } from './report';

  // The site has no window picture: the page is public, and the figures in
  // the row say what the visitor saw.
  interface Props {
    /** What the page knew regardless of the row: page, snapshot, window. */
    context: () => Fact[];
    version: string;
    /** The item a typed name means, with its snapshot figures, so a report from
     *  the footer is grouped with the open reports about the same item. */
    find?: (name: string) => { item: ReportItem; facts: Fact[] } | null;
  }
  let { context, version, find }: Props = $props();
  const LONG_PRESS_MS = 550;
  const SEND_TIMEOUT_MS = 40_000;

  let dialog: HTMLDialogElement;
  let opener: HTMLElement | null = null;
  let row = $state<{ name: string; item?: ReportItem; facts: Fact[] } | null>(null);
  let typedItem = $state('');
  let type = $state<ReportType>('wrong');
  let note = $state('');
  let unticked = $state(new Set<string>());
  let open = $state<OpenReports | null>(null);
  let pageFacts = $state.raw<Fact[]>([]);
  let ref = $state('');
  let contact = $state('');
  let sending = $state(false);
  let sent = $state(false);
  let failed = $state<{ outcome: Exclude<SendOutcome, 'sent'>; code: string } | null>(null);
  // What went before under this reference and may have been kept.
  let unconfirmed: string[] = [];
  let copied = $state<'done' | 'failed' | null>(null);
  let loaded = false;

  const TYPE_LABEL: Record<ReportType, MessageKey> = { wrong: 'report.type.wrong', broke: 'report.type.broke', confusing: 'report.type.confusing', idea: 'report.type.idea' };
  const PROMPT: Record<ReportType, MessageKey> = { wrong: 'report.prompt.wrong', broke: 'report.prompt.broke', confusing: 'report.prompt.confusing', idea: 'report.prompt.idea' };

  function show(target: HTMLTableRowElement | null) {
    if (dialog.open) return;
    const el = target?.closest<HTMLElement>('[data-report-item]');
    const slug = el?.dataset.reportItem;
    const item = slug ? { slug, name: el?.dataset.reportName || slug } : undefined;
    const name = item?.name ?? (target?.cells[0]?.textContent ?? '').replace(/\s+/g, ' ').trim();
    opener = target ? target.querySelector<HTMLElement>('a, button') : (document.activeElement as HTMLElement | null);
    row = { name, item, facts: target ? rowFacts(target) : [] };
    type = item || !target ? 'wrong' : 'broke';
    note = ''; typedItem = ''; unticked = new Set(); copied = null;
    pageFacts = [...context(), { key: 'Site version', value: version }]; ref = newReportRef(); contact = ''; sending = false; sent = false; failed = null; unconfirmed = [];
    if (!loaded) {
      loaded = true;
      void fetch('/open-reports.json').then((r) => (r.ok ? r.json() : null)).then((v: OpenReports | null) => { open = v; }, () => { open = null; });
    }
    dialog.showModal();
    void tick().then(() => dialog.querySelector<HTMLElement>(target ? '.type-choice button[aria-pressed="true"]' : 'input')?.focus());
  }

  /** From the footer: a report with the item typed in, for keyboard and screen-reader visitors. */
  export function openBlank() {
    show(null);
  }

  // A pointer on a link or on selected text keeps the browser's own menu
  // (open in a new tab, copy).
  function rowOf(event: Event, pointer: boolean): HTMLTableRowElement | null {
    const target = event.target as Element | null;
    const tr = target?.closest<HTMLTableRowElement>('tbody tr');
    if (!tr || !tr.closest('table')?.tHead || tr.closest('dialog')) return null;
    if (pointer && target?.closest('a[href]')) return null;
    const selection = getSelection();
    if (selection?.toString().trim() && selection.containsNode(tr, true)) return null;
    // The price story opened under a row belongs to that row.
    return tr.cells.length === 1 && !tr.dataset.reportItem ? tr.previousElementSibling as HTMLTableRowElement | null ?? tr : tr;
  }

  /** Right-click on a market row. */
  export function contextmenu(event: MouseEvent) {
    if (press) { clearTimeout(press.timer); press = null; }
    const kind = (event as PointerEvent).pointerType;
    const pointer = kind === 'mouse' || kind === 'touch' || kind === 'pen' || event.detail > 0;
    const tr = rowOf(event, pointer);
    if (!tr) return;
    event.preventDefault();
    show(tr);
  }

  // Phones: a long press on a row, which iOS never reports as a context menu.
  let press: { timer: ReturnType<typeof setTimeout>; x: number; y: number } | null = null;
  let pressed = false;
  export function pointerdown(event: PointerEvent) {
    pressed = false;
    if (event.pointerType !== 'touch') return;
    const tr = rowOf(event, true);
    if (!tr) return;
    press = { x: event.clientX, y: event.clientY, timer: setTimeout(() => { press = null; pressed = true; show(tr); }, LONG_PRESS_MS) };
  }
  export function pointermove(event: PointerEvent) {
    if (press && Math.hypot(event.clientX - press.x, event.clientY - press.y) > 10) { clearTimeout(press.timer); press = null; }
  }
  export function pointerup() {
    if (press) { clearTimeout(press.timer); press = null; }
  }
  /** The tap that ends a long press does not also follow the row's link. */
  export function click(event: MouseEvent) {
    if (pressed) { event.preventDefault(); event.stopPropagation(); pressed = false; }
  }

  function openedLine(issue: OpenIssue & { item: ReportItem }): string {
    const name = issue.item.name;
    const date = issue.opened ? new Date(`${issue.opened}T12:00:00Z`).toLocaleDateString(formatLocale(), { day: 'numeric', month: 'short', year: 'numeric' }) : '';
    return date ? t('report.openedOn', { name, date }) : t('report.openedAbout', { name });
  }
  const factId = (f: Fact, i: number) => `${i}|${f.key}`;
  const pageId = (f: Fact) => `page|${f.key}`;
  function toggle(id: string, on: boolean) {
    const next = new Set(unticked);
    if (on) next.delete(id); else next.add(id);
    unticked = next;
  }
  let typed = $derived(row && !row.name && typedItem.trim() ? find?.(typedItem.trim()) ?? null : null);
  let facts = $derived(row ? (row.facts.length ? row.facts : typed?.facts ?? []) : []);
  let fields = $derived.by((): IssueFields | null => {
    if (!row) return null;
    const item = row.item ?? typed?.item;
    const name = row.name || typed?.item.name || typedItem.trim();
    const sent = facts.filter((f, i) => !f.private && !unticked.has(factId(f, i)));
    return {
      type, item, subject: name, note,
      groups: [...(name ? [{ title: row.name ? `Row · ${name}` : name, facts: sent }] : []), { title: 'Page', facts: pageFacts.filter((f) => !unticked.has(pageId(f))) }],
      surface: 'Website', version: unticked.has(pageId({ key: 'Site version', value: '' })) ? 'Not given' : version, os: null,
    };
  });
  let link = $derived(fields ? issueLink(fields) : null);
  let matches = $derived(type === 'wrong' && (row?.item ?? typed?.item) ? alreadyReported(open, [row?.item ?? typed?.item]) : []);

  async function copy() {
    if (!fields || !link) return;
    try {
      await navigator.clipboard.writeText(reportText(fields, link.url));
      copied = 'done';
    } catch {
      copied = 'failed';
    }
  }
  async function deliver(report: PrivateReport): Promise<number | null> {
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), SEND_TIMEOUT_MS);
    try {
      const response = await fetch('/api/feedback/report', { method: 'POST', credentials: 'omit', redirect: 'error', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(report), signal: controller.signal });
      return response.status;
    } catch {
      return null;
    } finally {
      clearTimeout(timeout);
    }
  }
  async function send() {
    if (!fields || sending) return;
    sending = true;
    failed = null;
    const report = privateReport(fields, { ref, surface: 'website', contact, picture: null });
    const version = JSON.stringify(report);
    const outcome = sendOutcome(await deliver(report), unconfirmed.some((earlier) => earlier !== version));
    sending = false;
    if (outcome !== 'sent') {
      failed = { outcome, code: reportCode(ref) };
      if (outcome === 'unconfirmed') unconfirmed.push(version);
      if (outcome === 'earlier') { ref = newReportRef(); unconfirmed = []; }
      return;
    }
    sent = true;
    await tick();
    dialog.querySelector<HTMLElement>('header button')?.focus();
  }
  function close() {
    if (!sending) dialog.close();
  }
  function closed() {
    // Closing now would lose the note if the send fails. A browser can close
    // the sheet on a second Escape or a back gesture whatever the page asks.
    if (sending) { dialog.showModal(); return; }
    row = null;
    if (opener?.isConnected) opener.focus();
    opener = null;
  }
</script>

<dialog bind:this={dialog} class="cryptobox site-report" aria-labelledby="site-report-title" oncancel={(event) => { if (sending) event.preventDefault(); }} onclose={closed}>
  {#if row && sent}
    <form method="dialog">
      <header>
        <h3 id="site-report-title">{t('report.done.sent')}</h3>
        <button type="submit" class="btn">{t('report.close')}</button>
      </header>
      <p>{t('report.sentThanks')}</p>
      <div class="note">
        <span class="caption">{t('report.sentCode')}</span>
        <p class="code">{reportCode(ref)}</p>
      </div>
      <p>{t('report.sentHow')} <a href="https://discord.gg/rTEsjdk8hy" target="_blank" rel="noopener noreferrer">Discord</a></p>
    </form>
  {:else if row}
    <form method="dialog" onsubmit={(event) => event.preventDefault()}>
      <header>
        <h3 id="site-report-title">{row.name ? t('report.site.title', { name: row.name }) : t('report.site.blankTitle')}</h3>
        <button type="button" class="btn" {@attach busy(() => sending)} onclick={close}>{t('report.close')}</button>
      </header>
      <div class="fields" inert={sending}>
      <div class="ui-segmented type-choice" role="group" aria-label={t('report.type')} {@attach roving()}>
        {#each REPORT_TYPES as value (value)}
          <button type="button" aria-pressed={type === value} onclick={() => (type = value)}>{t(TYPE_LABEL[value])}</button>
        {/each}
      </div>
      {#if !row.name}
        <label class="note">
          <span class="caption">{t('report.site.itemLabel')}</span>
          <input class="ui-input" type="text" bind:value={typedItem} placeholder={t('report.site.itemPlaceholder')} />
        </label>
      {/if}
      {#if facts.length || pageFacts.length}
        <fieldset class="facts">
          <legend class="caption">{t('report.facts')}</legend>
          {#each facts as fact, i (i)}
            <label class="fact">
              <input type="checkbox" disabled={fact.private} checked={!fact.private && !unticked.has(factId(fact, i))} onchange={(e) => toggle(factId(fact, i), e.currentTarget.checked)} />
              <span class="k">{fact.key}</span><span class="v">{fact.private ? t('report.hidden') : fact.value}</span>
            </label>
          {/each}
          {#each pageFacts as fact (fact.key)}
            <label class="fact">
              <input type="checkbox" checked={!unticked.has(pageId(fact))} onchange={(e) => toggle(pageId(fact), e.currentTarget.checked)} />
              <span class="k">{fact.key}</span><span class="v">{fact.value}</span>
            </label>
          {/each}
        </fieldset>
      {/if}
      {#if matches.length}
        <div class="matches">
          <span class="caption">{t('report.already')}</span>
          {#each matches as issue (issue.number)}
            <a href={issueUrl(issue.number)} target="_blank" rel="noopener noreferrer"><span class="num">#{issue.number}</span> {openedLine(issue)}</a>
          {/each}
          <p class="fine">{t('report.site.addHint')}</p>
        </div>
      {/if}
      <label class="note">
        <span class="caption">{t('report.note')} <span class="opt">({t('report.noteOptional')})</span></span>
        <textarea class="ui-input" rows="3" bind:value={note} placeholder={t(PROMPT[type])}></textarea>
      </label>
      <div class="note">
        <label class="contact">
          <span class="caption">{t('report.contact')} <span class="opt">({t('report.contactHint')})</span></span>
          <input class="ui-input" type="text" autocomplete="off" spellcheck="false" maxlength={MAX_CONTACT} bind:value={contact} aria-describedby="site-report-contact-help" />
        </label>
        <p class="fine" id="site-report-contact-help">{t('report.contactHelp')}</p>
      </div>
      </div>
      <p class="fine">{t('report.private')} <a href={HANDLING_URL} target="_blank" rel="noopener noreferrer">{t('report.handling')}</a></p>
      <p class="fine">{t('report.site.public')}</p>
      {#if failed}<p class="err" role="alert">{t(`report.failed.${failed.outcome}`, { code: failed.code })}</p>{/if}
      <p class="fine" aria-live="polite">{#if copied === 'done'}{t('report.site.copied')} <a href="https://discord.gg/rTEsjdk8hy" target="_blank" rel="noopener noreferrer">Discord</a>{:else if copied === 'failed'}{t('report.site.copyFailed')}{/if}</p>
      <footer>
        <button type="button" class="btn" {@attach busy(() => sending)} onclick={close}>{t('report.point.cancel')}</button>
        <button type="button" class="btn" onclick={copy}>{t('report.site.copy')}</button>
        {#if link}<a class="btn" href={link.url} target="_blank" rel="noopener noreferrer" {@attach busy(() => sending)} onclick={() => setTimeout(close)}>{t('report.post')}</a>{/if}
        <button type="button" class="btn primary" {@attach busy(() => sending)} onclick={send}>{t(sending ? 'report.sending' : failed ? 'report.sendAgain' : 'report.send')}</button>
      </footer>
    </form>
  {/if}
</dialog>

<style>
  dialog.site-report { max-width: 34rem; }
  .site-report header { flex-direction: row; align-items: center; gap: var(--s2); }
  .site-report h3 { flex: 1; }
  .site-report header .btn { color: var(--rail-fg); background: transparent; border-color: var(--rail-muted); }
  .caption { font: 600 var(--text-caption)/1.4 var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .caption .opt { text-transform: none; letter-spacing: 0; font-weight: 400; }
  fieldset.facts { border: 1px solid var(--hairline); padding: 0; margin: 0; }
  fieldset.facts legend { padding: 0 0 var(--s2); }
  .site-report .fact { flex-direction: row; align-items: baseline; gap: var(--s2); padding: var(--s1) var(--s2); border-bottom: 1px var(--rule) var(--hairline); text-transform: none; letter-spacing: 0; font-size: var(--text-control); color: var(--fg); }
  .site-report .fact:last-child { border-bottom: 0; }
  .fact .k { color: var(--muted); min-width: 7rem; font-family: var(--font-ui); }
  .fact .v { font-family: var(--font-mono); overflow-wrap: anywhere; }
  .matches { display: flex; flex-direction: column; gap: var(--s1); }
  .matches .num { font-family: var(--font-mono); }
  .site-report .note { text-transform: none; letter-spacing: 0; color: var(--fg); font-size: var(--text-control); }
  .fields { display: flex; flex-direction: column; gap: inherit; min-width: 0; }
  .site-report .note { display: flex; flex-direction: column; gap: var(--s2); }
  .site-report .contact { text-transform: none; letter-spacing: 0; color: var(--fg); font-size: var(--text-control); }
  .site-report p { margin: 0; }
  .code { font: 600 var(--text-section)/var(--leading-body) var(--font-mono); user-select: all; }
  .note textarea { min-height: 4.5rem; resize: vertical; }
  .fine { margin: 0; color: var(--muted); font-size: var(--text-caption); line-height: var(--leading-body); }
  .site-report footer { flex-wrap: wrap; }
</style>
