// Point-and-report: what a player marked, what the app knew about it, and the
// report that carries both: sent privately to the maintainer, or posted to the
// public tracker.
import type { OpenIssue, OpenReports, PrivateReport } from '../../contracts/desktop';
import { signatureText } from '../feedback/feedback';

export type ReportType = 'wrong' | 'broke' | 'confusing' | 'idea';
export const REPORT_TYPES: ReportType[] = ['wrong', 'broke', 'confusing', 'idea'];

export interface Rect { x: number; y: number; w: number; h: number }

export interface Fact {
  key: string;
  value: string;
  /** Another player's name: shown blacked out and never sent. */
  private?: boolean;
}

export interface ReportItem { slug: string; name: string }

export type RegionKind = 'cell' | 'row' | 'table' | 'panel' | 'control';

export interface Region extends Rect {
  kind: RegionKind;
  name: string;
  facts: Fact[];
  item?: ReportItem;
  element?: Element;
}

export interface Mark extends Rect {
  kind: RegionKind | 'box';
  name: string;
  facts: Fact[];
  item?: ReportItem;
}

const PANELS = '.ui-panel, section, [role="region"], dialog[open], .ui-notice, .general-banner, .action-banner, .view-header, nav, aside, header, footer, [data-report-area]';
const CONTROLS = 'button, a[href], .tag, input, [role="tab"]';
const MAX_REGIONS = 4000;
const MAX_TEXT = 80;

const clean = (text: string | null | undefined) => (text ?? '').replace(/\s+/g, ' ').trim();
const short = (text: string) => (text.length > MAX_TEXT ? `${cut(text, MAX_TEXT - 1)}…` : text);

/** The start of a text, never ending in half an emoji. */
function cut(text: string, max: number): string {
  const start = text.slice(0, max);
  return start.length < text.length && /[\uD800-\uDBFF]$/.test(start) ? start.slice(0, -1) : start;
}
/** Half an emoji, which a paste can leave behind, refuses the whole report. */
const wellFormed = (text: string) => text.replace(/\p{Surrogate}/gu, '\uFFFD');

/** TennoWorth's window inside the page: on Linux the page also holds a
 *  transparent margin around the window. */
export function windowRect(): Rect {
  const app = document.documentElement.hasAttribute('data-window-inset') ? document.getElementById('app') : null;
  if (!app) return { x: 0, y: 0, w: innerWidth, h: innerHeight };
  const r = app.getBoundingClientRect();
  return { x: Math.round(r.left), y: Math.round(r.top), w: Math.round(r.width), h: Math.round(r.height) };
}

/** What of an element shows in the window, measured from the window's corner. */
function visibleRect(el: Element, frame: Rect): Rect | null {
  const r = el.getBoundingClientRect();
  let x0 = Math.max(frame.x, r.left), y0 = Math.max(frame.y, r.top);
  let x1 = Math.min(frame.x + frame.w, r.right), y1 = Math.min(frame.y + frame.h, r.bottom);
  // A row scrolled out of its pane is not on screen, whatever its box says.
  for (let a = el.parentElement; a && a !== document.body; a = a.parentElement) {
    const style = getComputedStyle(a);
    if (style.overflowX === 'visible' && style.overflowY === 'visible') continue;
    const c = a.getBoundingClientRect();
    if (style.overflowX !== 'visible') { x0 = Math.max(x0, c.left); x1 = Math.min(x1, c.right); }
    if (style.overflowY !== 'visible') { y0 = Math.max(y0, c.top); y1 = Math.min(y1, c.bottom); }
  }
  if (x1 - x0 < 4 || y1 - y0 < 4) return null;
  const style = getComputedStyle(el);
  if (style.visibility === 'hidden' || style.display === 'none' || Number(style.opacity) === 0) return null;
  return { x: x0 - frame.x, y: y0 - frame.y, w: x1 - x0, h: y1 - y0 };
}

const isMarked = (el: Element | null | undefined) => !!el?.closest('[data-report-private]');

/** Whether a report must leave this element out: it, an ancestor, or its
 *  table column's header is marked private. */
export function isPrivate(el: Element | null | undefined): boolean {
  if (!el) return false;
  if (isMarked(el)) return true;
  const cell = el.closest<HTMLTableCellElement>('td, th');
  return !!cell && cell.closest('tbody') !== null && isMarked(headerOf(cell));
}

function headerOf(cell: HTMLTableCellElement): HTMLTableCellElement | null {
  const table = cell.closest('table');
  const head = table?.tHead?.rows[table.tHead.rows.length - 1];
  if (!head) return null;
  let col = 0;
  for (const c of Array.from(cell.parentElement?.children ?? [])) {
    if (c === cell) break;
    col += (c as HTMLTableCellElement).colSpan || 1;
  }
  let at = 0;
  for (const h of Array.from(head.cells)) {
    if (at === col) return h;
    at += h.colSpan || 1;
    if (at > col) return null;
  }
  return null;
}

function itemOf(row: Element | null): ReportItem | undefined {
  const el = row?.closest<HTMLElement>('[data-report-item]');
  const slug = el?.dataset.reportItem;
  if (!el || !slug) return undefined;
  return { slug, name: el.dataset.reportName || slug };
}

function rowName(row: HTMLTableRowElement): string {
  const item = itemOf(row);
  if (item) return item.name;
  const first = row.cells[0];
  if (!first || isPrivate(first) || isPrivate(headerOf(first))) return '';
  const named = first.querySelector('.item-id, a, strong');
  return short(named && !isPrivate(named) ? readText(named) : readText(first));
}

function readText(el: Element, header = false): string {
  const copy = el.cloneNode(true) as Element;
  copy.querySelectorAll(header ? 'button svg, [aria-hidden="true"], .sr-only, [data-report-private]' : 'button, [aria-hidden="true"], [data-report-private]').forEach((n) => n.remove());
  return clean(copy.textContent);
}

function cellFact(cell: HTMLTableCellElement): Fact | null {
  const header = headerOf(cell);
  const key = short(clean(header?.getAttribute('aria-label') || (header ? readText(header, true) : '')));
  if (!key) return null;
  if (isPrivate(cell) || isPrivate(header)) return { key, value: '', private: true };
  const value = short(readText(cell));
  return value ? { key, value } : null;
}

export function rowFacts(row: HTMLTableRowElement): Fact[] {
  return Array.from(row.cells).flatMap((cell) => cellFact(cell) ?? []);
}

function heading(el: Element): string {
  const label = el.getAttribute('aria-label') ?? (el.getAttribute('aria-labelledby') ? clean(document.getElementById(el.getAttribute('aria-labelledby')!)?.textContent) : '');
  if (label) return short(clean(label));
  const h = el.querySelector('h1, h2, h3, h4, legend, caption, summary');
  return h && !isPrivate(h) ? short(readText(h)) : '';
}

export function collectRegions(root: Element, frame: Rect, skip?: Element | null): Region[] {
  const out: Region[] = [];
  const push = (el: Element, region: Omit<Region, keyof Rect | 'element'>) => {
    if (out.length >= MAX_REGIONS || (skip && skip.contains(el))) return;
    const rect = visibleRect(el, frame);
    if (rect) out.push({ ...rect, ...region, element: el });
  };
  for (const row of Array.from(root.querySelectorAll<HTMLTableRowElement>('tbody tr'))) {
    if (!row.closest('table')?.tHead) continue;
    const name = rowName(row);
    const item = itemOf(row);
    push(row, { kind: 'row', name, facts: rowFacts(row), item });
    for (const cell of Array.from(row.cells)) {
      const fact = cellFact(cell);
      if (!fact) continue;
      push(cell, { kind: 'cell', name: `${fact.key} · ${name}`, facts: [fact, ...(item ? [] : [{ key: 'Row', value: name }])], item });
    }
  }
  for (const table of Array.from(root.querySelectorAll('table'))) {
    const scroller = table.closest('.scroll') ?? table;
    push(scroller, { kind: 'table', name: heading(scroller) || heading(table.closest(PANELS) ?? table), facts: [] });
  }
  for (const panel of Array.from(root.querySelectorAll(PANELS))) {
    push(panel, { kind: 'panel', name: heading(panel), facts: [] });
  }
  for (const control of Array.from(root.querySelectorAll(CONTROLS))) {
    if (control.closest('tbody tr')) continue;
    if (isPrivate(control)) continue;
    const name = short(control.getAttribute('aria-label') ? clean(control.getAttribute('aria-label')) : readText(control) || clean((control as HTMLInputElement).placeholder));
    if (name) push(control, { kind: 'control', name, facts: [] });
  }
  return out;
}

const isModal = (el: Element) => { try { return el.matches(':modal'); } catch { return false; } };

/** What the player can see to point at: the top modal dialog while one is
 *  open, since everything under it is covered, else the whole page. */
export function pointableRoot(doc: Document, skip?: Element | null): Element {
  const modals = Array.from(doc.querySelectorAll('dialog[open]')).filter((d) => isModal(d) && !(skip && skip.contains(d)));
  return modals.at(-1) ?? doc.body;
}

/** Rectangles of other players' names on screen, blacked out in the picture by default.
 *  A private column header hides its whole column. */
export function privateRects(root: Element, frame: Rect): Rect[] {
  const hidden = new Set<Element>(root.querySelectorAll('[data-report-private]'));
  for (const th of Array.from(root.querySelectorAll<HTMLTableCellElement>('thead th[data-report-private]'))) {
    const table = th.closest('table');
    for (const row of Array.from(table?.tBodies ?? []).flatMap((b) => Array.from(b.rows))) {
      for (const cell of Array.from(row.cells)) if (headerOf(cell) === th) hidden.add(cell);
    }
  }
  return Array.from(hidden).flatMap((el) => visibleRect(el, frame) ?? []);
}

const area = (r: Rect) => r.w * r.h;
const contains = (r: Rect, x: number, y: number) => x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h;

export function regionsAt(regions: Region[], x: number, y: number): Region[] {
  return regions.filter((r) => contains(r, x, y)).sort((a, b) => area(a) - area(b));
}

/** A dragged box: it takes the facts of the row (or smallest region) it covers most. */
export function boxMark(box: Rect, regions: Region[]): Mark {
  const overlap = (r: Rect) => Math.max(0, Math.min(box.x + box.w, r.x + r.w) - Math.max(box.x, r.x)) * Math.max(0, Math.min(box.y + box.h, r.y + r.h) - Math.max(box.y, r.y));
  const inside = regions.filter((r) => overlap(r) > 0 && overlap(r) >= area(r) * 0.5);
  const best = inside.filter((r) => r.kind === 'row').sort((a, b) => overlap(b) - overlap(a))[0] ?? inside.sort((a, b) => area(b) - area(a))[0];
  return { ...box, kind: 'box', name: best?.name ?? '', facts: best?.facts ?? [], item: best?.item };
}

export function markOf(region: Region): Mark {
  const { element: _element, ...mark } = region;
  return mark;
}

/** The marks plus a margin, widened to a readable shape: a thin strip is
 *  unreadable at drawer width, and a lone cell needs its row around it. */
export function cropRect(marks: Rect[], viewport: { w: number; h: number }, pad = 24, maxAspect = 2.4, minWidth = 560): Rect {
  if (!marks.length) return { x: 0, y: 0, w: viewport.w, h: viewport.h };
  let x0 = Math.min(...marks.map((m) => m.x)) - pad;
  let y0 = Math.min(...marks.map((m) => m.y)) - pad;
  let x1 = Math.max(...marks.map((m) => m.x + m.w)) + pad;
  let y1 = Math.max(...marks.map((m) => m.y + m.h)) + pad;
  x0 = Math.max(0, x0); y0 = Math.max(0, y0); x1 = Math.min(viewport.w, x1); y1 = Math.min(viewport.h, y1);
  const minW = Math.min(viewport.w, minWidth);
  if (x1 - x0 < minW) {
    const grow = minW - (x1 - x0);
    x0 = Math.max(0, x0 - grow / 2);
    x1 = Math.min(viewport.w, x0 + minW);
    x0 = Math.max(0, x1 - minW);
  }
  const minH = Math.min(viewport.h, (x1 - x0) / maxAspect);
  if (y1 - y0 < minH) {
    const grow = minH - (y1 - y0);
    y0 = Math.max(0, y0 - grow / 2);
    y1 = Math.min(viewport.h, y0 + minH);
    y0 = Math.max(0, y1 - minH);
  }
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

export interface FactGroup { title: string; facts: Fact[] }

const cellText = (s: string) => s.replace(/[\\|]/g, '\\$&').replace(/[\r\n]+/g, ' ');

/** The facts as GitHub markdown: one table per mark, private values left
 *  out. A mark with nothing to tabulate (a button, a panel) keeps its title,
 *  which says what was marked. */
export function factsMarkdown(groups: FactGroup[]): string {
  return groups
    .map((g) => ({ ...g, facts: g.facts.filter((f) => !f.private) }))
    .filter((g) => g.facts.length || g.title)
    .map((g) => `**${cellText(g.title)}**${g.facts.length ? `\n\n| | |\n|---|---|\n${g.facts.map((f) => `| ${cellText(f.key)} | ${cellText(f.value)} |`).join('\n')}` : ''}`)
    .join('\n\n');
}

const REPO = 'https://github.com/tennoworth/tennoworth';
/** Leave room for browser and OS URL handling; the saved file carries the rest. */
export const MAX_LINK = 6000;

export interface IssueFields {
  type: ReportType;
  /** The item a wrong-number report is about. */
  item?: ReportItem;
  /** What the marks are about, for the title when there is no item. */
  subject: string;
  note: string;
  groups: FactGroup[];
  surface: string;
  version: string;
  os: string | null;
  /** The app state sent with Something broke: all of it, and the problem codes in it. */
  diagnostics?: { text: string; signatures: string[] };
}

const TITLES: Record<ReportType, string> = { wrong: 'Price looks wrong', broke: 'Something broke', confusing: 'Confusing', idea: 'Idea' };

function linkWith(fields: IssueFields, groups: FactGroup[]): string {
  const params = new URLSearchParams();
  const about = fields.type === 'wrong' && fields.item ? fields.item.name : fields.subject;
  const title = about ? `${TITLES[fields.type]}: ${about}` : TITLES[fields.type];
  const facts = factsMarkdown(groups);
  const note = fields.note.trim();
  const os = fields.os ?? '';
  switch (fields.type) {
    case 'wrong':
      params.set('template', 'wrong-number.yml');
      params.set('title', title);
      params.set('item', fields.item ? `${fields.item.name} (${fields.item.slug})` : fields.subject || cut(fields.note.trim().split('\n')[0], 120) || 'Not marked');
      if (facts) params.set('shown', facts);
      if (note) params.set('expected', note);
      break;
    case 'broke':
      params.set('template', 'bug-report.yml');
      params.set('title', title);
      if (note) params.set('happened', note);
      {
        const attachments = [facts, fields.diagnostics?.text.trim()].filter(Boolean).join('\n\n');
        if (attachments) params.set('attachments', attachments);
      }
      break;
    default:
      params.set('template', 'improvement.yml');
      params.set('title', title);
      if (note) params.set(fields.type === 'idea' ? 'suggestion' : 'friction', note);
      if (facts) params.set('attachments', facts);
  }
  // The improvement form keeps no version fields; its facts carry them.
  if (fields.type === 'wrong' || fields.type === 'broke') {
    params.set('surface', fields.surface);
    params.set('version', fields.version);
    if (os) params.set('operating-system', os);
  }
  return `${REPO}/issues/new?${params}`;
}

/** The issue form link with as much as fits. `trimmed` says facts or the note
 *  were cut, `stateLeftOut` that only the problem codes of the app state went. */
export function issueLink(fields: IssueFields): { url: string; trimmed: boolean; stateLeftOut: boolean } {
  try {
    return fittedLink({ ...fields, note: wellFormed(fields.note) });
  } catch {
    // The empty form still opens, and the finish screen offers the whole report.
    return { url: `${REPO}/issues/new/choose`, trimmed: true, stateLeftOut: !!fields.diagnostics };
  }
}

function fittedLink(fields: IssueFields): { url: string; trimmed: boolean; stateLeftOut: boolean } {
  const full = linkWith(fields, fields.groups);
  if (full.length <= MAX_LINK) return { url: full, trimmed: false, stateLeftOut: false };
  if (!fields.diagnostics) return { ...trimmedLink(fields), stateLeftOut: false };
  // The codes group reports of one fault, so they stay; the least serious,
  // which come last, give way before they crowd out what the player wrote.
  let signatures = fields.diagnostics.signatures;
  while (encodeURIComponent(signatureText(signatures)).length > MAX_LINK / 4) signatures = signatures.slice(0, -1);
  const codes = { ...fields, diagnostics: { text: signatureText(signatures), signatures } };
  const short = linkWith(codes, codes.groups);
  return { ...(short.length <= MAX_LINK ? { url: short, trimmed: false } : trimmedLink(codes)), stateLeftOut: true };
}

function trimmedLink(fields: IssueFields): { url: string; trimmed: boolean } {
  // The figures are the evidence: a long note gives up its tail before they go.
  const noteBudget = MAX_LINK / 2;
  if (encodeURIComponent(fields.note).length > noteBudget) {
    let n = fields.note.length;
    while (n > 0 && encodeURIComponent(cut(fields.note, n)).length > noteBudget) n = Math.floor(n * 0.9);
    const shorter = { ...fields, note: cut(fields.note, n) };
    const url = linkWith(shorter, shorter.groups);
    return url.length <= MAX_LINK ? { url, trimmed: true } : trimmedLink(shorter);
  }
  // Marks are what the report is about, so the shared context goes first.
  let groups = fields.groups.map((g) => ({ ...g, facts: [...g.facts] }));
  for (;;) {
    const last = [...groups].reverse().find((g) => g.facts.length);
    if (!last) break;
    last.facts.pop();
    groups = groups.filter((g) => g.facts.length);
    const url = linkWith(fields, groups);
    if (url.length <= MAX_LINK) return { url, trimmed: true };
  }
  // Even the note alone is too long: keep as much of it as fits.
  let lo = 0, hi = fields.note.length;
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    if (linkWith({ ...fields, note: cut(fields.note, mid) }, []).length <= MAX_LINK) lo = mid; else hi = mid - 1;
  }
  return { url: linkWith({ ...fields, note: cut(fields.note, lo) }, []), trimmed: true };
}

export function issueUrl(number: number): string {
  return `${REPO}/issues/${number}`;
}

/** The report as GitHub markdown, for pasting into an issue: a link cannot fill in a comment. */
export function commentText(fields: IssueFields): string {
  return wellFormed([fields.note.trim(), factsMarkdown(fields.groups), fields.diagnostics?.text.trim(), `${fields.surface} ${fields.version}${fields.os ? ` · ${fields.os}` : ''}`].filter(Boolean).join('\n\n'));
}

/** The report as plain text, for the inbox, the saved file and Discord. */
export function reportText(fields: IssueFields, link?: string): string {
  const about = fields.type === 'wrong' && fields.item ? `${fields.item.name} (${fields.item.slug})` : fields.subject;
  const lines = [`${TITLES[fields.type]}${about ? `: ${about}` : ''}`, ''];
  if (fields.note.trim()) lines.push(fields.note.trim(), '');
  for (const g of fields.groups) {
    const facts = g.facts.filter((f) => !f.private);
    lines.push(g.title, ...facts.map((f) => `  ${f.key}: ${f.value}`), '');
  }
  if (fields.diagnostics) lines.push(fields.diagnostics.text.trim(), '');
  lines.push(`${fields.surface} ${fields.version}${fields.os ? ` · ${fields.os}` : ''}`);
  if (link) lines.push('', `Post it on GitHub: ${link}`);
  return wellFormed(lines.join('\n'));
}

/** The Discord name a player may leave for a reply, at most what the inbox keeps. */
export const MAX_CONTACT = 64;
export const HANDLING_URL = 'https://github.com/tennoworth/tennoworth/blob/main/docs/feedback-inbox.md#who-can-read-it';

export function newReportRef(): string {
  return Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) => byte.toString(16).padStart(2, '0')).join('');
}

/** What a player quotes to ask about a report or have it deleted. */
export const reportCode = (ref: string) => ref.slice(0, 8);

export function privateReport(fields: IssueFields, options: { ref: string; surface: PrivateReport['surface']; contact: string; picture: string | null }): PrivateReport {
  return {
    v: 1, ref: options.ref, kind: fields.type, surface: options.surface,
    version: cut(fields.version, 64), os: fields.os === null ? null : cut(fields.os, 64),
    item: fields.item?.slug ?? null, text: reportText(fields),
    contact: cut(wellFormed(options.contact).trim(), MAX_CONTACT) || null, picture: options.picture,
  };
}

export type SendOutcome = 'sent' | 'earlier' | 'refused' | 'busy' | 'unconfirmed';

/** What an answer from the inbox means for the player; null when none came.
 *  `changed`: a different version of the report went before under this reference. */
export function sendOutcome(status: number | null, changed: boolean): SendOutcome {
  if (status === 204) return 'sent';
  // 409: kept by an earlier press whose answer never arrived, and fixed since.
  if (status === 409) return changed ? 'earlier' : 'sent';
  if (status === 400 || status === 413 || status === 422) return 'refused';
  if (status === 429) return 'busy';
  return 'unconfirmed';
}

/** No answer, or one that says the upload took too long. */
export const mayBeSlow = (status: number | null) => status === null || status === 408 || status === 504 || status === 524;

/** Open reports about the marked items, each issue once. */
export function alreadyReported(open: OpenReports | null, items: (ReportItem | undefined)[]): (OpenIssue & { item: ReportItem })[] {
  if (!open) return [];
  const seen = new Set<number>();
  return items
    .flatMap((item) => (item ? (open.items[item.slug] ?? []).map((issue) => ({ ...issue, item })) : []))
    .filter((issue) => !seen.has(issue.number) && !!seen.add(issue.number));
}

/** Local calendar date, for the saved file's name. */
export function fileDate(now: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
}
