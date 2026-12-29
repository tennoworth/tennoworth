<script lang="ts">
  import { onDestroy, tick, untrack } from 'svelte';
  import type { ClipboardCapability, OpenIssue, OpenReports, ReportCapability, SavedReport } from '../../contracts/desktop';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import type { MessageKey } from '../../i18n/en';
  import { busy, roving } from '../../ui/keyboard-actions';
  import Toast from '../../ui/Toast.svelte';
  import { createToastQueue } from '../../ui/toast-queue.svelte';
  import { capturedSnapshot, hasRecentProblems, reportText as diagnosticsText, type captureDiagnostics, type DiagnosticsCapture } from '../feedback/feedback';
  import {
    alreadyReported, boxMark, collectRegions, commentText, cropRect, fileDate, HANDLING_URL, issueLink, issueUrl, markOf, MAX_CONTACT, mayBeSlow, newReportRef, pointableRoot, privateRects, privateReport, regionsAt,
    reportCode, reportText, REPORT_TYPES, sendOutcome, windowRect, type Fact, type FactGroup, type IssueFields, type Mark, type Rect, type Region, type ReportType, type SendOutcome,
  } from './report';

  interface Props {
    services: ReportCapability & ClipboardCapability & { desktopOpenExternalUrl(url: string): Promise<boolean> };
    /** What the app knows regardless of the marks: version, view, window. */
    context: () => Fact[];
    surface: () => { version: string; os: string | null };
    /** The app state, sent with Something broke unless the player leaves it out. */
    diagnostics: () => ReturnType<typeof captureDiagnostics>;
    onclosed?: () => void;
  }
  let { services, context, surface, diagnostics, onclosed }: Props = $props();
  const svc = untrack(() => services);

  const MAX_MARKS = 3;
  const DISCORD = 'https://discord.gg/rTEsjdk8hy';

  type Stage = 'idle' | 'capturing' | 'pointing' | 'review' | 'done';
  type Done = { kind: 'sent' | 'github' | 'add' | 'saved'; url?: string; number?: number; saved?: SavedReport | null; pictureLeftOut?: boolean; copy?: string };

  let stage = $state<Stage>('idle');
  let picture = $state<HTMLImageElement | null>(null);
  let pictureFailed = $state(false);
  let viewport = $state.raw({ x: 0, y: 0, w: 0, h: 0 });
  // The picture holds the whole page, the window and the margin around it.
  let page = $state.raw({ w: 0, h: 0 });
  let regions: Region[] = [];
  let hidden: Rect[] = [];
  let marks = $state<Mark[]>([]);
  let hover = $state<{ rect: Rect; name: string } | null>(null);
  let under = $state.raw<Region[]>([]);
  let depth = $state(0);
  let drag: { x0: number; y0: number; x1: number; y1: number } | null = null;

  let type = $state<ReportType | null>(null);
  let crop = $state<'marks' | 'all' | 'none'>('marks');
  let blackout = $state(true);
  let extra = $state<Rect[]>([]);
  let brushing = $state(false);
  let note = $state('');
  let unticked = $state(new Set<string>());
  let open = $state<OpenReports | null>(null);
  let done = $state<Done | null>(null);
  let ref = $state('');
  let contact = $state('');
  let sending = $state(false);
  let sendFailed = $state<{ outcome: Exclude<SendOutcome, 'sent'>; code: string; copy: string; slow: boolean } | null>(null);
  // What went before under this reference and may have been kept.
  let unconfirmed: string[] = [];
  // What became of a report the player closed while it was under way.
  const notices = createToastQueue(8000, { lasting: true });
  let acted = $state(false);
  onDestroy(notices.dispose);
  // The copy a failed send left on disk, so pressing Send again writes one
  // only for a report that has changed.
  let kept: { content: string; path: string } | null = null;
  let working = $state(false);
  let copyStatus = $state<'copied' | 'failed' | 'textFailed' | null>(null);
  let captured = $state.raw<DiagnosticsCapture | null>(null);
  let reading = $state(false);
  let captures = 0;
  let includeState = $state(true);
  let includeHistory = $state(true);
  let stateLeftOut = $state(false);
  let saveError = $state<string | null>(null);
  let noBrowserUrl = $state<string | null>(null);
  let formOpened = $state(false);
  let trimmed = $state(false);
  let folderFailed = $state(false);
  let lastPng = $state<string | null>(null);

  let pointDialog: HTMLDialogElement;
  let reviewDialog: HTMLDialogElement;
  let canvas = $state<HTMLCanvasElement>();
  let opener: HTMLElement | null = null;

  let menu = $state<{ x: number; y: number; row: HTMLTableRowElement; priced: boolean } | null>(null);
  let menuEl = $state<HTMLElement>();

  const frames = () => new Promise<void>((resolve) => requestAnimationFrame(() => requestAnimationFrame(() => resolve())));

  /** Start a report: from a row's menu (that row marked, straight to review) or from Send feedback. */
  export async function start(options: { row?: Element; type?: ReportType } = {}): Promise<void> {
    if (stage !== 'idle') return;
    opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    stage = 'capturing';
    reset(options.type ?? null);
    void readState();
    await frames();
    void svc.openReports().then((value) => { open = value; }, () => { open = null; });
    await takePicture();
    viewport = windowRect();
    page = { w: innerWidth, h: innerHeight };
    regions = collectRegions(pointableRoot(document, pointDialog), viewport, reviewDialog);
    hidden = privateRects(document.body, viewport);
    const preset = options.row ? regions.find((r) => r.element === options.row) : undefined;
    if (preset) marks = [markOf(preset)];
    // Without a picture there is nothing to point at: the review says why.
    if (preset || !picture) {
      await openReview();
    } else {
      await showPoint();
    }
  }

  function reset(initialType: ReportType | null) {
    marks = []; hover = null; under = []; depth = 0; drag = null;
    type = initialType; crop = 'marks'; blackout = true; extra = []; brushing = false; note = '';
    unticked = new Set(); open = null; done = null; copyStatus = null; saveError = null; noBrowserUrl = null; formOpened = false;
    trimmed = false; stateLeftOut = false; includeState = true; includeHistory = true; lastPng = null; pictureFailed = false; folderFailed = false;
    ref = newReportRef(); contact = ''; working = false; sending = false; sendFailed = null; kept = null; unconfirmed = [];
  }

  // Read as the report starts, before the player's next steps change it.
  async function readState() {
    const id = ++captures;
    const capture = diagnostics();
    captured = capture.now;
    reading = true;
    const settled = await capture.settled;
    if (id !== captures) return;
    captured = settled;
    reading = false;
  }

  async function takePicture() {
    picture = null;
    try {
      const bytes = new Uint8Array(await svc.captureReportPicture());
      const img = new Image();
      img.src = `data:image/png;base64,${toBase64(bytes)}`;
      await img.decode();
      picture = img;
    } catch {
      pictureFailed = true;
      crop = 'none';
    }
  }

  async function showPoint() {
    stage = 'pointing';
    await tick();
    if (!pointDialog.open) pointDialog.showModal();
    pointDialog.querySelector<HTMLElement>('.point-bar button.primary')?.focus();
  }

  function finish() {
    if (reviewDialog?.open) reviewDialog.close();
    if (pointDialog?.open) pointDialog.close();
    stage = 'idle';
    picture = null;
    regions = []; hidden = [];
    if (opener?.isConnected) opener.focus();
    opener = null;
    onclosed?.();
  }

  function point(event: MouseEvent) {
    const stageRect = (event.currentTarget as HTMLElement).getBoundingClientRect();
    return { x: ((event.clientX - stageRect.left) / stageRect.width) * viewport.w, y: ((event.clientY - stageRect.top) / stageRect.height) * viewport.h };
  }
  function current(): Region | undefined { return under[Math.min(depth, under.length - 1)]; }
  function showHover() {
    const region = current();
    hover = region ? { rect: region, name: region.kind === 'row' ? t('report.kind.row', { name: region.name }) : region.name } : null;
  }
  function onMove(event: MouseEvent) {
    const p = point(event);
    if (drag) {
      drag.x1 = p.x; drag.y1 = p.y;
      hover = { rect: dragRect(), name: t('report.point.box') };
      return;
    }
    const next = regionsAt(regions, p.x, p.y);
    if (next[0] !== under[0]) depth = 0;
    under = next;
    showHover();
  }
  function dragRect(): Rect {
    const d = drag!;
    return { x: Math.min(d.x0, d.x1), y: Math.min(d.y0, d.y1), w: Math.abs(d.x1 - d.x0), h: Math.abs(d.y1 - d.y0) };
  }
  function onDown(event: MouseEvent) {
    if (event.button !== 0) return;
    const p = point(event);
    drag = { x0: p.x, y0: p.y, x1: p.x, y1: p.y };
  }
  function onUp() {
    if (!drag) return;
    const box = dragRect();
    drag = null;
    if (marks.length >= MAX_MARKS) return;
    if (box.w > 12 && box.h > 12) {
      const mark = boxMark(box, regions);
      marks = [...marks, mark];
    } else {
      const region = current();
      if (region && !marks.some((m) => m.x === region.x && m.y === region.y && m.w === region.w && m.h === region.h)) marks = [...marks, markOf(region)];
    }
    showHover();
  }
  function onWheel(event: WheelEvent) {
    event.preventDefault();
    depth = Math.max(0, Math.min(under.length - 1, depth + (event.deltaY > 0 ? 1 : -1)));
    showHover();
  }
  function onPointKey(event: KeyboardEvent) {
    if (stage !== 'pointing') return;
    if (event.key === ']') { depth = Math.min(depth + 1, Math.max(0, under.length - 1)); showHover(); }
    if (event.key === '[') { depth = Math.max(0, depth - 1); showHover(); }
    if (event.key === 'Backspace' && marks.length) marks = marks.slice(0, -1);
  }
  function markName(mark: Mark): string {
    if (mark.kind === 'box') return mark.name ? t('report.point.boxAround', { name: mark.name }) : t('report.point.box');
    return mark.kind === 'row' ? t('report.kind.row', { name: mark.name }) : mark.name;
  }

  async function openReview() {
    stage = 'review';
    hover = null;
    if (!picture) crop = 'none';
    else if (!marks.length) crop = 'all';
    await tick();
    if (!reviewDialog.open) reviewDialog.showModal();
    draw();
    reviewDialog.querySelector<HTMLElement>('.type-choice button')?.focus();
  }
  async function markAgain() {
    unticked = new Set();
    reviewDialog.close();
    stage = 'pointing';
    await tick();
    pointDialog.querySelector<HTMLElement>('.point-bar button.primary')?.focus();
  }

  let groups = $derived.by((): (FactGroup & { id: string })[] => {
    const markGroups = marks.map((m, i) => ({ id: `m${i}`, title: t('report.factsGroup.mark', { n: i + 1, name: markName(m) }), facts: m.facts }));
    return [...markGroups, { id: 'app', title: t('report.factsGroup.app'), facts: stage === 'idle' ? [] : context() }];
  });
  const factId = (group: string, index: number) => `${group}|${index}`;
  function toggleFact(id: string, on: boolean) {
    const next = new Set(unticked);
    if (on) next.delete(id); else next.add(id);
    unticked = next;
  }
  let sentGroups = $derived(groups.map((g) => ({ title: g.title, facts: g.facts.filter((f, i) => !f.private && !unticked.has(factId(g.id, i))) })));
  let reportItem = $derived(marks.find((m) => m.item)?.item);
  let matches = $derived(type === 'wrong' ? alreadyReported(open, marks.map((m) => m.item)) : []);

  // A report holds only what the review has shown.
  let waiting = $derived(type === 'broke' && includeState && reading);
  let snapshot = $derived(captured && type === 'broke' ? capturedSnapshot(captured, includeHistory) : null);

  // The version and system are facts like any other: unticked, they stay here.
  const ticked = (key: string) => sentGroups.at(-1)?.facts.some((f) => f.key === key) ?? false;
  function fields(): IssueFields {
    const s = surface();
    return {
      type: type ?? 'broke',
      item: reportItem,
      subject: marks[0] ? markName(marks[0]) : '',
      note,
      groups: sentGroups,
      surface: 'Desktop app',
      version: ticked('App') ? s.version : 'Not given',
      os: ticked('OS') ? s.os : null,
      diagnostics: snapshot && includeState ? { text: diagnosticsText(snapshot), signatures: snapshot.signatures } : undefined,
    };
  }

  function token(name: string): string {
    return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  }
  let view = $derived(crop === 'marks' ? cropRect(marks, { w: viewport.w || 1, h: viewport.h || 1 }) : { x: 0, y: 0, w: viewport.w, h: viewport.h });

  function draw() {
    const c = canvas;
    if (!c || !picture || crop === 'none') return;
    const k = picture.naturalWidth / page.w;
    const v = view;
    c.width = Math.max(1, Math.round(v.w * k));
    c.height = Math.max(1, Math.round(v.h * k));
    const ctx = c.getContext('2d');
    if (!ctx) return;
    ctx.drawImage(picture, (viewport.x + v.x) * k, (viewport.y + v.y) * k, v.w * k, v.h * k, 0, 0, c.width, c.height);
    const at = (r: Rect) => [(r.x - v.x) * k, (r.y - v.y) * k, r.w * k, r.h * k] as const;
    ctx.fillStyle = token('--fg');
    if (blackout) for (const r of hidden) ctx.fillRect(...at(r));
    for (const r of extra) ctx.fillRect(...at(r));
    ctx.strokeStyle = token('--fg');
    // Sized to the picture, so the numbers stay readable when it is shown small.
    const size = Math.max(20 * k, c.width / 40);
    ctx.lineWidth = Math.max(3 * k, size / 7);
    marks.forEach((m, i) => {
      const [x, y, w, h] = at(m);
      ctx.strokeRect(x, y, w, h);
      const tagY = y >= size ? y - size : y;
      ctx.fillStyle = token('--fg');
      ctx.fillRect(x - 1.5 * k, tagY, size, size);
      ctx.fillStyle = token('--bg');
      ctx.font = `600 ${Math.round(size * 0.65)}px ${token('--font-mono') || 'monospace'}`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(String(i + 1), x - 1.5 * k + size / 2, tagY + size / 2);
    });
  }
  $effect(() => {
    void [crop, blackout, extra, marks, picture, view];
    if (stage === 'review') untrack(draw);
  });

  let brushFrom: { x: number; y: number } | null = null;
  function canvasPoint(event: PointerEvent) {
    const b = canvas!.getBoundingClientRect();
    return { x: view.x + ((event.clientX - b.left) / b.width) * view.w, y: view.y + ((event.clientY - b.top) / b.height) * view.h };
  }
  function brushDown(event: PointerEvent) {
    if (!brushing) return;
    brushFrom = canvasPoint(event);
    canvas!.setPointerCapture(event.pointerId);
  }
  function brushUp(event: PointerEvent) {
    if (!brushFrom) return;
    const p = canvasPoint(event);
    const r = { x: Math.min(brushFrom.x, p.x), y: Math.min(brushFrom.y, p.y), w: Math.abs(p.x - brushFrom.x), h: Math.abs(p.y - brushFrom.y) };
    brushFrom = null;
    if (r.w > 3 && r.h > 3) extra = [...extra, r];
  }

  async function pngBase64(): Promise<string | null> {
    if (crop === 'none' || !picture || !canvas) return null;
    draw();
    const blob = await new Promise<Blob | null>((resolve) => canvas!.toBlob(resolve, 'image/png'));
    if (!blob) return null;
    return toBase64(new Uint8Array(await blob.arrayBuffer()));
  }
  function toBase64(bytes: Uint8Array): string {
    let binary = '';
    for (let i = 0; i < bytes.length; i += 0x8000) binary += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return btoa(binary);
  }

  function writeCopy(png: string | null, link: string, f: IssueFields): Promise<SavedReport> {
    const subject = f.type === 'wrong' && f.item ? f.item.name : f.subject || 'report';
    return svc.saveReport({ date: fileDate(new Date()), subject, text: reportText(f, link), pngBase64: png });
  }
  // The player can close a report, or start the next, while any of these is
  // under way: only the report still on screen takes the result.
  const onScreen = (id: number) => id === captures && stage === 'review';
  function saveFailed(id: number, error: unknown) {
    if (onScreen(id)) saveError = String(error);
    else notices.push(t('report.closedUnsaved', { error: String(error) }), 'error');
  }
  async function copyPicture(png: string | null) {
    if (!png) return;
    const id = captures;
    const status = await svc.copyReportPicture(png).then(() => 'copied' as const, () => 'failed' as const);
    if (id === captures) copyStatus = status;
  }
  async function copyNote(f = fields()) {
    const id = captures;
    const status = await svc.copyText(commentText(f)).then(() => 'copied' as const, () => 'textFailed' as const);
    if (id === captures) copyStatus = status;
  }
  async function showFiles() {
    const id = captures;
    try { await svc.showSavedReports(); } catch { if (id === captures) folderFailed = true; }
  }
  async function openLink(url: string) {
    const id = captures;
    noBrowserUrl = null;
    const opened = await svc.desktopOpenExternalUrl(url).catch(() => false);
    if (id !== captures) return;
    if (!opened) noBrowserUrl = url;
    else if (url !== DISCORD) formOpened = true;
  }

  async function post(issue?: OpenIssue) {
    if (working || waiting || !type) return;
    const id = captures;
    working = acted = true;
    saveError = null;
    sendFailed = null;
    copyStatus = null;
    try {
      const posted = fields();
      const png = await pngBase64();
      // Closing the review cancels a post: nothing more is copied or opened.
      if (!onScreen(id)) return;
      lastPng = png;
      const link = issueLink(posted);
      // A comment is pasted whole, so nothing is cut from it.
      trimmed = !issue && link.trimmed;
      stateLeftOut = !issue && link.stateLeftOut;
      const url = issue ? issueUrl(issue.number) : link.url;
      const saved = await writeCopy(png, url, posted).catch((error) => { saveFailed(id, error); return null; });
      if (!onScreen(id)) return;
      await (issue ? copyNote(posted) : copyPicture(png));
      if (!onScreen(id)) return;
      if (copyStatus === 'copied') copyStatus = null;
      await openLink(url);
      if (!onScreen(id)) return;
      done = issue ? { kind: 'add', url, number: issue.number, saved } : { kind: 'github', url, saved };
      stage = 'done';
      await tick();
      reviewDialog.querySelector<HTMLElement>('.done-actions button')?.focus();
    } finally {
      if (id === captures) working = false;
    }
  }

  async function send() {
    if (working || waiting || !type) return;
    const id = captures;
    working = sending = acted = true;
    saveError = null;
    sendFailed = null;
    const code = reportCode(ref);
    try {
      const sent = fields();
      const report = privateReport(sent, { ref, surface: 'desktop', contact, picture: null });
      const png = await pngBase64();
      const version = JSON.stringify([report, png]);
      const changed = unconfirmed.some((earlier) => earlier !== version);
      const answer = await svc.sendReport({ ...report, picture: png }).catch(() => null);
      const status = answer?.status ?? null;
      const outcome = sendOutcome(status, changed);
      const pictureLeftOut = outcome === 'sent' && !!answer?.pictureLeftOut;
      let copy = '', error = '';
      if (outcome !== 'sent' || pictureLeftOut) {
        const content = `${reportText(sent)}\n${png ?? ''}`;
        copy = id === captures && kept?.content === content ? kept.path : '';
        if (!copy) {
          try {
            const saved = await writeCopy(png, issueLink(sent).url, sent);
            copy = saved.picture ?? saved.text;
            if (id === captures) kept = { content, path: copy };
          } catch (failure) {
            error = String(failure);
          }
        }
      }
      if (!onScreen(id)) {
        const parts = [
          t(`report.closed.${outcome}`, { code }),
          pictureLeftOut && t('report.sentNoPicture'),
          copy && t(pictureLeftOut ? 'report.sentCopy' : 'report.failed.saved', { path: copy }),
          error && t('report.saveFailed', { error }),
        ];
        notices.push(parts.filter(Boolean).join(' '), outcome !== 'sent' || error ? 'error' : pictureLeftOut ? 'info' : 'success');
        return;
      }
      if (error) saveError = error;
      if (outcome !== 'sent') {
        if (outcome === 'unconfirmed') unconfirmed.push(version);
        if (outcome === 'earlier') { ref = newReportRef(); unconfirmed = []; }
        sendFailed = { outcome, code, copy, slow: !!png && outcome === 'unconfirmed' && mayBeSlow(status) };
        return;
      }
      lastPng = pictureLeftOut ? null : png;
      done = { kind: 'sent', pictureLeftOut, copy };
      stage = 'done';
      await tick();
      reviewDialog.querySelector<HTMLElement>('.done-actions button')?.focus();
    } finally {
      if (id === captures) working = sending = false;
    }
  }

  async function saveOnly() {
    if (working || waiting || !type) return;
    const id = captures;
    working = acted = true;
    saveError = null;
    try {
      const reviewed = fields();
      const png = await pngBase64();
      // Closing the review does not take back a save the player asked for.
      const saved = await writeCopy(png, issueLink(reviewed).url, reviewed).catch((error) => { saveFailed(id, error); return null; });
      if (!saved || !onScreen(id)) return;
      done = { kind: 'saved', saved };
      stage = 'done';
      await tick();
      reviewDialog.querySelector<HTMLElement>('.done-actions button')?.focus();
    } finally {
      if (id === captures) working = false;
    }
  }

  function openedLine(issue: OpenIssue & { item: { name: string } }): string {
    const name = issue.item.name;
    const date = issue.opened ? new Date(`${issue.opened}T12:00:00Z`).toLocaleDateString(formatLocale(), { day: 'numeric', month: 'short', year: 'numeric' }) : '';
    return date ? t('report.openedOn', { name, date }) : t('report.openedAbout', { name });
  }
  const TYPE_LABEL: Record<ReportType, MessageKey> = { wrong: 'report.type.wrong', broke: 'report.type.broke', confusing: 'report.type.confusing', idea: 'report.type.idea' };
  const PROMPT: Record<ReportType, MessageKey> = { wrong: 'report.prompt.wrong', broke: 'report.prompt.broke', confusing: 'report.prompt.confusing', idea: 'report.prompt.idea' };
  function typeLabel(value: ReportType): string {
    return t(TYPE_LABEL[value]);
  }

  /** Right-click on a table row: report that row. Returns whether the menu opened. */
  export function rowMenu(event: MouseEvent): boolean {
    if (stage !== 'idle') return false;
    const row = (event.target as Element | null)?.closest<HTMLTableRowElement>('tbody tr');
    const selection = getSelection();
    if (row && selection?.toString().trim() && selection.containsNode(row, true)) return false;
    if (!row || !row.closest('table')?.tHead || row.closest('dialog')) return false;
    event.preventDefault();
    menu = { x: event.clientX, y: event.clientY, row, priced: !!row.closest('[data-report-item]') };
    void tick().then(() => {
      const el = menuEl;
      if (!el) return;
      const r = el.getBoundingClientRect();
      if (menu && r.right > innerWidth) menu = { ...menu, x: Math.max(0, innerWidth - r.width - 8) };
      if (menu && r.bottom > innerHeight) menu = { ...menu, y: Math.max(0, innerHeight - r.height - 8) };
      el.querySelector<HTMLElement>('button')?.focus();
    });
    return true;
  }
  function closeMenu(restore = true) {
    const row = menu?.row;
    menu = null;
    if (restore && row?.isConnected) (row.querySelector<HTMLElement>('a, button') ?? row).focus?.();
  }
  function chooseMenu(kind: 'price' | 'row') {
    const row = menu?.row;
    closeMenu(false);
    if (row) void start({ row, type: kind === 'price' ? 'wrong' : undefined });
  }
  function menuKey(event: KeyboardEvent) {
    if (event.key === 'Escape') { event.preventDefault(); closeMenu(); }
  }
  $effect(() => {
    if (!menu) return;
    const away = (event: Event) => { if (menuEl && !menuEl.contains(event.target as Node)) closeMenu(false); };
    const later = setTimeout(() => { addEventListener('pointerdown', away, true); addEventListener('scroll', away, true); addEventListener('blur', away); });
    return () => { clearTimeout(later); removeEventListener('pointerdown', away, true); removeEventListener('scroll', away, true); removeEventListener('blur', away); };
  });

  function containFocus(event: KeyboardEvent) {
    if (event.key !== 'Tab') return;
    const root = event.currentTarget as HTMLElement;
    const controls = [...root.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), textarea, summary, a[href], [tabindex="0"]')].filter((el) => el.getClientRects().length > 0);
    const first = controls[0], last = controls.at(-1);
    const outside = !controls.includes(document.activeElement as HTMLElement);
    if (outside || (event.shiftKey ? document.activeElement === first : document.activeElement === last)) {
      event.preventDefault();
      (event.shiftKey ? last : first)?.focus();
    }
  }
</script>

<!-- In the page from the first Send, Post or Save, so its first message is read
     out. A modal dialog covers the page, so the open one holds the messages. -->
{#snippet closedNotices(place: 'corner' | 'top' | 'flow')}
  {#if acted}<Toast toasts={notices.toasts} ondismiss={notices.dismiss} {place} />{/if}
{/snippet}
{#if stage === 'idle' || stage === 'capturing'}{@render closedNotices('top')}{/if}

{#if menu}
  <div class="report-menu" role="menu" aria-label={t('report.menu.label')} bind:this={menuEl} style="left:{menu.x}px;top:{menu.y}px" tabindex="-1" onkeydown={menuKey} {@attach roving(':scope > button')}>
    {#if menu.priced}<button type="button" role="menuitem" onclick={() => chooseMenu('price')}>{t('report.menu.price')}</button>{/if}
    <button type="button" role="menuitem" onclick={() => chooseMenu('row')}>{t('report.menu.row')}</button>
  </div>
{/if}

<p class="sr-only" role="status">{stage === 'capturing' ? t('report.point.taking') : ''}</p>

<dialog bind:this={pointDialog} class="report-point" aria-label={t('report.point.title')} oncancel={(event) => { event.preventDefault(); if (stage === 'pointing') finish(); }} onkeydown={(event) => { onPointKey(event); containFocus(event); }}>
  {#if stage === 'pointing'}{@render closedNotices('corner')}{/if}
  {#if stage !== 'idle'}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="point-stage" onmousemove={stage === 'pointing' ? onMove : undefined} onmousedown={stage === 'pointing' ? onDown : undefined} onmouseup={stage === 'pointing' ? onUp : undefined} onwheel={stage === 'pointing' ? onWheel : undefined}>
      {#if picture}<img src={picture.src} alt="" draggable="false" style="left:{(-viewport.x / viewport.w) * 100}%;top:{(-viewport.y / viewport.h) * 100}%;width:{(page.w / viewport.w) * 100}%;height:{(page.h / viewport.h) * 100}%" />{/if}
      {#each marks as m, i (i)}
        <div class="mark" style="left:{(m.x / viewport.w) * 100}%;top:{(m.y / viewport.h) * 100}%;width:{(m.w / viewport.w) * 100}%;height:{(m.h / viewport.h) * 100}%"><span>{i + 1}</span></div>
      {/each}
      {#if hover && stage === 'pointing'}
        <div class={['hover', { below: hover.rect.y < 28 }]} style="left:{(hover.rect.x / viewport.w) * 100}%;top:{(hover.rect.y / viewport.h) * 100}%;width:{(hover.rect.w / viewport.w) * 100}%;height:{(hover.rect.h / viewport.h) * 100}%"><span>{hover.name}{#if under.length > 1}&nbsp; [ ] {Math.min(depth, under.length - 1) + 1}/{under.length}{/if}</span></div>
      {/if}
    </div>
    {#if stage === 'pointing'}
      <div class="point-bar" role="toolbar" aria-label={t('report.point.title')}>
        <strong>{t('report.point.title')}</strong>
        <span class="hint">{t('report.point.hint')}</span>
        <span class="count" aria-live="polite">{t('report.point.count', { n: marks.length, max: MAX_MARKS })}</span>
        <button type="button" class="btn primary" onclick={openReview}>{t('report.point.review')}</button>
        <button type="button" class="btn" onclick={() => finish()}>{t('report.point.cancel')}</button>
      </div>
    {/if}
  {/if}
</dialog>

<dialog bind:this={reviewDialog} class="cryptobox report-review" aria-labelledby="report-title" oncancel={(event) => { event.preventDefault(); finish(); }} onkeydown={containFocus}>
  {#if stage === 'review'}
    <form method="dialog" onsubmit={(event) => event.preventDefault()}>
      <header>
        <h3 id="report-title">{t('report.title')}</h3>
        {#if picture}<button type="button" class="btn" disabled={working} onclick={markAgain}>{t('report.markAgain')}</button>{/if}
        <button type="button" class="btn" onclick={() => finish()}>{t('report.close')}</button>
      </header>
      {@render closedNotices('flow')}
      <div class="body" inert={sending}>
        <div class="part">
          <span class="caption" id="report-type">{t('report.type')}</span>
          <div class="ui-segmented type-choice" role="group" aria-labelledby="report-type" {@attach roving()}>
            {#each REPORT_TYPES as value (value)}
              <button type="button" aria-pressed={type === value} onclick={() => (type = value)}>{typeLabel(value)}</button>
            {/each}
          </div>
        </div>
        <div class="part">
          <span class="caption">{t('report.picture', { n: marks.length })}</span>
          {#if pictureFailed}
            <p class="ui-notice">{t('report.pictureFailed')}</p>
          {:else}
            {#if crop === 'none'}
              <p class="no-picture">{t('report.noPicture')}</p>
            {:else}
              <div class="picture" role="img" aria-label={t('report.pictureAlt')}><canvas bind:this={canvas} class={{ brushing }} onpointerdown={brushDown} onpointerup={brushUp}></canvas></div>
            {/if}
            <div class="ui-toolbar">
              <div class="ui-segmented" role="group" aria-label={t('report.crop.label')} {@attach roving()}>
                <button type="button" aria-pressed={crop === 'marks'} disabled={!marks.length} onclick={() => (crop = 'marks')}>{t('report.crop.marks')}</button>
                <button type="button" aria-pressed={crop === 'all'} onclick={() => (crop = 'all')}>{t('report.crop.all')}</button>
                <button type="button" aria-pressed={crop === 'none'} onclick={() => (crop = 'none')}>{t('report.crop.none')}</button>
              </div>
              {#if crop !== 'none'}
                <button type="button" class="btn" aria-pressed={brushing} onclick={() => (brushing = !brushing)}>{brushing ? t('report.hiding') : t('report.hideMore')}</button>
                {#if extra.length}<button type="button" class="btn ghost" onclick={() => (extra = extra.slice(0, -1))}>{t('report.undoHide')}</button>{/if}
              {/if}
            </div>
            {#if crop !== 'none'}
              <label class="check"><input type="checkbox" bind:checked={blackout} /> <span>{t('report.blackout')}</span></label>
            {/if}
          {/if}
        </div>
        {#if matches.length}
          <div class="part">
            <span class="caption">{t('report.already')}</span>
            <ul class="matches">
              {#each matches as issue (issue.number)}
                <li><span><span class="num">#{issue.number}</span> {openedLine(issue)}</span><button type="button" class="btn" {@attach busy(() => working || waiting)} onclick={() => post(issue)}>{t('report.addTo')}</button></li>
              {/each}
            </ul>
          </div>
        {/if}
        <fieldset class="part facts">
          <legend class="caption">{t('report.facts')}</legend>
          {#each groups as group (group.id)}
            <div class="group">{group.title}</div>
            {#if group.facts.length}
              {#each group.facts as fact, i (i)}
                <label class="fact">
                  <input type="checkbox" disabled={fact.private} checked={!fact.private && !unticked.has(factId(group.id, i))} onchange={(event) => toggleFact(factId(group.id, i), event.currentTarget.checked)} />
                  <span class="k">{fact.key}</span>
                  <span class={['v', { muted: fact.private }]}>{fact.private ? t('report.hidden') : fact.value}</span>
                </label>
              {/each}
            {/if}
          {/each}
        </fieldset>
        {#if type === 'broke' && snapshot}
          <div class="part" data-testid="report-state">
            <label class="check"><input type="checkbox" bind:checked={includeState} /> <span>{t('feedback.include')}</span></label>
            <p class="fine">{t('feedback.snapshotContents')}</p>
            {#if includeState}
              {#if hasRecentProblems(captured)}
                <label class="check"><input type="checkbox" bind:checked={includeHistory} /> <span>{t('feedback.includeHistory')}</span></label>
                <p class="fine">{t('feedback.historyHolds')}</p>
              {/if}
              <details class="state">
                <summary>{t('feedback.review')}</summary>
                <pre>{JSON.stringify(snapshot, null, 2)}</pre>
              </details>
            {/if}
          </div>
        {/if}
        <label class="part note">
          <span class="caption">{t('report.note')} <span class="opt">({t('report.noteOptional')})</span></span>
          <textarea class="ui-input" rows="3" bind:value={note} placeholder={t(type ? PROMPT[type] : 'report.prompt.none')}></textarea>
        </label>
        <div class="part">
          <label class="contact">
            <span class="caption">{t('report.contact')} <span class="opt">({t('report.contactHint')})</span></span>
            <input class="ui-input" type="text" autocomplete="off" spellcheck="false" maxlength={MAX_CONTACT} bind:value={contact} aria-describedby="report-contact-help" />
          </label>
          <p class="fine" id="report-contact-help">{t('report.contactHelp')}</p>
        </div>
      </div>
      <footer>
        <p class="fine">{t('report.private')} <a href={HANDLING_URL} target="_blank" rel="noopener noreferrer">{t('report.handling')}</a></p>
        <p class="fine">{type ? t('report.public') : t('report.pickType')}</p>
        <p class="fine waiting" role="status">{waiting ? t('report.waiting') : ''}</p>
        {#if sendFailed}<p class="err" role="alert">{[t(`report.failed.${sendFailed.outcome}`, { code: sendFailed.code }), sendFailed.slow && t('report.failed.slow'), sendFailed.copy && t('report.failed.saved', { path: sendFailed.copy })].filter(Boolean).join(' ')}</p>{/if}
        {#if saveError}<p class="err" role="alert">{t('report.saveFailed', { error: saveError })}</p>{/if}
        <div class="actions">
          {#if sendFailed?.slow}<button type="button" class="btn lg without" aria-pressed={crop === 'none'} disabled={working} onclick={() => (crop = crop !== 'none' ? 'none' : marks.length ? 'marks' : 'all')}>{t('report.crop.none')}</button>{/if}
          <button type="button" class="btn lg" disabled={!type} {@attach busy(() => working || waiting)} onclick={saveOnly}>{t('report.save')}</button>
          <button type="button" class="btn lg" disabled={!type} {@attach busy(() => working || waiting)} onclick={() => post()}>{t('report.post')}</button>
          <button type="button" class="btn primary lg" disabled={!type} {@attach busy(() => working || waiting)} onclick={send}>{t(sending ? 'report.sending' : sendFailed ? 'report.sendAgain' : 'report.send')}</button>
        </div>
      </footer>
    </form>
  {:else if stage === 'done' && done}
    <form method="dialog" onsubmit={(event) => event.preventDefault()}>
      <header>
        <h3 id="report-title">{done.kind === 'sent' ? t('report.done.sent') : done.kind === 'saved' ? t('report.done.saved') : done.kind === 'add' ? t('report.done.add', { number: done.number ?? 0 }) : t('report.done.github')}</h3>
        <button type="button" class="btn" onclick={() => finish()}>{t('report.close')}</button>
      </header>
      {@render closedNotices('flow')}
      <div class="body">
        <p>{t('report.done.summary', { type: type ? typeLabel(type) : '', marks: marks.length, picture: lastPng || (done.kind === 'saved' && done.saved?.picture) ? 'yes' : 'no' })}</p>
        {#if done.kind === 'sent'}
          <p>{t('report.sentThanks')}</p>
          {#if done.pictureLeftOut}<p>{t('report.sentNoPicture')}{#if done.copy}{' '}{t('report.sentCopy', { path: done.copy })}{/if}</p>{/if}
          <span class="caption">{t('report.sentCode')}</span>
          <p class="code">{reportCode(ref)}</p>
          <p>{t('report.sentHow')}</p>
          <div class="ui-toolbar done-actions">
            <button type="button" class="btn" onclick={() => openLink(DISCORD)}>{t('report.openDiscord')}</button>
            {#if done.copy}<button type="button" class="btn ghost" onclick={showFiles}>{t('report.showFiles')}</button>{/if}
          </div>
        {:else if done.kind === 'saved'}
          <span class="caption">{t('report.savedTo')}</span>
          <p class="paths">{#if done.saved?.picture}{done.saved.picture}<br />{/if}{done.saved?.text}</p>
          <p>{t('report.savedHow')}</p>
          <div class="ui-toolbar done-actions">
            <button type="button" class="btn primary" onclick={showFiles}>{t('report.showFiles')}</button>
            <button type="button" class="btn" onclick={() => openLink(DISCORD)}>{t('report.openDiscord')}</button>
          </div>
        {:else}
          <ol class="steps">
            {#if formOpened}
              <li>{done.kind === 'add' ? t('report.step.openedAdd', { number: done.number ?? 0 }) : t('report.step.opened')}</li>
            {:else}
              <li>{t('report.step.link')}{#if done.kind === 'add' || lastPng}{' '}{t('report.step.linkCopy', { button: t(done.kind === 'add' ? 'report.copyNote' : 'report.copyAgain') })}{/if}</li>
            {/if}
            {#if done.kind === 'add'}
              {#if copyStatus !== 'textFailed'}<li>{t('report.step.pasteNote')}</li>{/if}
              {#if lastPng}<li>{t('report.step.thenPicture')}</li>{/if}
            {:else if lastPng && copyStatus !== 'failed'}<li>{t('report.step.paste')}</li>{/if}
            <li>{t('report.step.create')}</li>
          </ol>
          <p class="muted">{t('report.step.replies')}</p>
          <div class="ui-toolbar done-actions">
            {#if done.kind === 'add' || trimmed || stateLeftOut}<button type="button" class="btn" onclick={() => copyNote()}>{t('report.copyNote')}</button>{/if}
            {#if lastPng}<button type="button" class="btn" onclick={() => copyPicture(lastPng)}>{t(done.kind === 'add' ? 'report.copyPicture' : 'report.copyAgain')}</button>{/if}
            <button type="button" class="btn" onclick={() => done?.url && openLink(done.url)}>{t(formOpened ? 'report.openAgain' : 'ui.retry')}</button>
            {#if done.saved}<button type="button" class="btn ghost" onclick={showFiles}>{t('report.showFiles')}</button>{/if}
          </div>
          <p class="status" aria-live="polite">{copyStatus === 'copied' ? t('report.copied') : copyStatus === 'failed' ? t('report.copyFailed') : copyStatus === 'textFailed' ? t('report.copyNoteFailed') : ''}</p>
          {#if stateLeftOut}<p class="fine">{t('report.stateLeftOut')}</p>{/if}
          {#if trimmed}<p class="fine">{t('report.trimmed')}</p>{/if}
          {#if done.saved}<p class="fine">{t('report.savedAlso', { path: done.saved.picture ?? done.saved.text })}</p>{/if}
        {/if}
        {#if saveError}<p class="err" role="alert">{t('report.saveFailed', { error: saveError })}</p>{/if}
        {#if folderFailed}<p class="err" role="alert">{t('report.folderFailed')}</p>{/if}
        {#if noBrowserUrl}
          <p class="err" role="alert">{t('report.noBrowser')}</p>
          <label>{t('report.link')}<textarea class="ui-input" readonly value={noBrowserUrl}></textarea></label>
        {/if}
      </div>
    </form>
  {/if}
</dialog>

<style>
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
  .report-menu {
    position: fixed;
    z-index: var(--layer-menu);
    display: flex;
    flex-direction: column;
    min-width: 14rem;
    padding: var(--s1) 0;
    background: var(--panel-2);
    border: 1px solid var(--fg);
    box-shadow: var(--shadow-pop);
  }
  .report-menu button {
    all: unset;
    box-sizing: border-box;
    min-height: var(--ctl);
    padding: var(--s1) var(--s3);
    font: var(--text-control)/var(--leading-control) var(--font-body);
    color: var(--fg);
    cursor: pointer;
  }
  .report-menu button:is(:hover, :focus-visible) { background: var(--fg); color: var(--bg); }

  dialog.report-point {
    inset: 0;
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 0;
    border: 0;
    background: var(--bg);
    overflow: hidden;
  }
  dialog.report-point::backdrop { background: transparent; }
  .point-stage { position: absolute; inset: 0; cursor: crosshair; user-select: none; }
  .point-stage img { position: absolute; max-width: none; display: block; pointer-events: none; }
  .mark, .hover { position: absolute; pointer-events: none; outline: 2px solid var(--fg); outline-offset: 1px; }
  .hover { outline-style: dashed; }
  .mark span, .hover span {
    position: absolute;
    left: -2px;
    bottom: 100%;
    padding: 0 var(--s1);
    background: var(--fg);
    color: var(--bg);
    font: 600 var(--text-caption)/1.6 var(--font-mono);
    white-space: nowrap;
  }
  .hover span { font-family: var(--font-ui); }
  .hover.below span { bottom: auto; top: 100%; }
  .point-bar {
    position: absolute;
    inset-inline: 0;
    top: var(--s3);
    width: fit-content;
    margin-inline: auto;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s2) var(--s3);
    max-width: calc(100% - 2 * var(--s3));
    padding: var(--s2) var(--s3);
    background: var(--panel);
    color: var(--fg);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-pop);
    font-size: var(--text-control);
  }
  .point-bar strong { font: 600 var(--text-control)/1 var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; }
  .point-bar .hint, .point-bar .count { color: var(--muted); }

  dialog.report-review {
    margin: 0 0 0 auto;
    width: min(38rem, 100vw);
    max-width: none;
    height: 100dvh;
    max-height: none;
    border-block: 0;
    border-right: 0;
  }
  :global(html[data-window-inset]) dialog.report-point {
    inset: var(--window-inset-top) var(--window-inset-side) var(--window-inset-bottom);
    width: calc(100vw - 2 * var(--window-inset-side));
    height: calc(100dvh - var(--window-inset-top) - var(--window-inset-bottom));
  }
  :global(html[data-window-inset]) dialog.report-review {
    margin: var(--window-inset-top) var(--window-inset-side) 0 auto;
    width: min(38rem, 100vw - 2 * var(--window-inset-side));
    height: calc(100dvh - var(--window-inset-top) - var(--window-inset-bottom));
  }
  dialog.report-review::backdrop { background: transparent; backdrop-filter: none; }
  dialog.report-review[open] { display: flex; flex-direction: column; }
  .report-review form { flex: 1 1 auto; min-height: 0; }
  .report-review header { flex-direction: row; align-items: center; gap: var(--s2); }
  .report-review h3 { flex: 1; }
  .report-review header .btn { color: var(--rail-fg); background: transparent; border-color: var(--rail-muted); }
  .body { display: flex; flex-direction: column; gap: var(--s4); overflow-y: auto; min-height: 0; flex: 1 1 auto; }
  .part { display: flex; flex-direction: column; gap: var(--s2); min-width: 0; }
  .caption { font: 600 var(--text-caption)/1.4 var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .caption .opt { text-transform: none; letter-spacing: 0; font-weight: 400; }
  canvas { width: 100%; height: auto; border: 1px solid var(--border); display: block; }
  canvas.brushing { cursor: crosshair; touch-action: none; }
  .no-picture { margin: 0; padding: var(--s3); background: var(--panel-2); color: var(--muted); }
  .report-review .check { flex-direction: row; align-items: baseline; gap: var(--s2); text-transform: none; letter-spacing: 0; font-size: var(--text-caption); color: var(--fg); }
  .matches { list-style: none; margin: 0; padding: 0; border: 1px solid var(--hairline); }
  .matches li { display: flex; gap: var(--s3); align-items: center; justify-content: space-between; padding: var(--s2); }
  .matches .num { font-family: var(--font-mono); }
  fieldset.facts { border: 1px solid var(--hairline); padding: 0; margin: 0; gap: 0; }
  fieldset.facts legend { padding: 0 0 var(--s2); }
  .group { font: 600 var(--text-caption)/1.4 var(--font-ui); letter-spacing: 0.1em; text-transform: uppercase; background: var(--panel-2); padding: var(--s1) var(--s2); border-bottom: 1px var(--rule) var(--hairline); }
  .report-review .fact { flex-direction: row; align-items: baseline; gap: var(--s2); padding: var(--s1) var(--s2); border-bottom: 1px var(--rule) var(--hairline); text-transform: none; letter-spacing: 0; font-size: var(--text-control); color: var(--fg); }
  .fact:last-child { border-bottom: 0; }
  .fact .k { color: var(--muted); min-width: 8rem; font-family: var(--font-ui); }
  .fact .v { font-family: var(--font-mono); overflow-wrap: anywhere; }
  .fact .v.muted { color: var(--muted); font-family: var(--font-ui); }
  .report-review :is(.note, .contact) { text-transform: none; letter-spacing: 0; color: var(--fg); font-size: var(--text-control); }
  .contact { display: flex; flex-direction: column; gap: var(--s2); }
  .note textarea { min-height: 5rem; resize: vertical; text-transform: none; }
  .report-review footer { flex-direction: column; align-items: stretch; gap: var(--s2); border-top: 1px var(--rule) var(--hairline); padding-top: var(--s3); }
  .report-review footer .actions { display: flex; justify-content: flex-end; gap: var(--s2); flex-wrap: wrap; }
  .report-review footer .without { margin-right: auto; }
  .fine { margin: 0; color: var(--muted); font-size: var(--text-caption); line-height: var(--leading-body); }
  .muted { color: var(--muted); }
  .steps { margin: 0; padding-left: var(--s5); display: flex; flex-direction: column; gap: var(--s2); }
  .paths { margin: 0; font-family: var(--font-mono); font-size: var(--text-caption); overflow-wrap: anywhere; }
  .waiting:empty { position: absolute; }
  .code { font: 600 var(--text-section)/var(--leading-body) var(--font-mono); user-select: all; }
  .status { margin: 0; min-height: 1.4em; }
  .body p { margin: 0; }
  .state summary { min-height: var(--ctl-xs); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .state pre { margin: 0; padding: var(--s2); background: var(--panel-2); font: var(--text-caption)/var(--leading-body) var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
</style>
