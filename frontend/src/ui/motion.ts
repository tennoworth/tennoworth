import { fromAction, type Attachment } from 'svelte/attachments';
import { tick } from 'svelte';
import { decodePage } from './decode';
import { fireworks } from './fireworks';

const OUT = 'cubic-bezier(0.2, 0.8, 0.2, 1)';
const IN_OUT = 'cubic-bezier(0.6, 0, 0.2, 1)';
const PANEL = '.wrap, .ui-panel, .card';
const RAIL = ':scope > .rail, :scope > h3:first-child, :scope > header';
const SELECTED = ['aria-pressed', 'aria-checked', 'aria-selected', 'aria-current'];
const LONG_WAIT_MS = 400;

let on = false;
const running = new Map<Animation, () => void>();
const settlers = new Set<() => void>();

export function startMotion(): () => void {
  on = true;
  document.documentElement.dataset.motion = 'flow';
  let width = innerWidth;
  const resized = () => { if (innerWidth !== width) { width = innerWidth; settleMotion(); } };
  addEventListener('resize', resized);
  document.addEventListener('click', fold, true);
  return () => { removeEventListener('resize', resized); document.removeEventListener('click', fold, true); settleMotion(); on = false; delete document.documentElement.dataset.motion; };
}

function moves(): boolean {
  if (!on || document.hidden || typeof Element.prototype.animate !== 'function') return false;
  return !matchMedia('(prefers-reduced-motion: reduce)').matches && !matchMedia('(forced-colors: active)').matches;
}

/** True when something was still moving, so the finished screen is yet to paint. */
export function settleMotion(): boolean {
  let moving = settle(true);
  for (const animation of document.getAnimations?.() ?? []) {
    if ((animation as CSSAnimation).animationName !== 'ink-unroll') continue;
    animation.finish();
    moving = true;
  }
  for (const line of document.querySelectorAll('.ink-wait')) { line.remove(); moving = true; }
  return moving;
}

function settle(travels: boolean): boolean {
  const ending = [...running].filter(([animation]) => travels || !((animation.effect as KeyframeEffect).target as Element | null)?.classList.contains('ink-travel'));
  const moving = ending.length > 0 || settlers.size > 0;
  for (const [animation, end] of ending) { animation.finish(); end(); }
  for (const stop of [...settlers]) stop();
  return moving;
}

function play(el: Element, frames: Keyframe[], ms: number, options: KeyframeAnimationOptions = {}, done?: () => void): Animation {
  const animation = el.animate(frames, { duration: ms, easing: OUT, fill: 'backwards', ...options });
  let ended = false;
  const end = () => { if (ended) return; ended = true; running.delete(animation); done?.(); };
  running.set(animation, end);
  animation.addEventListener('finish', end);
  animation.addEventListener('cancel', end);
  return animation;
}

const folding = new WeakMap<Element, Animation>();
function fold(event: Event): void {
  const from = event.target as Element | null;
  const box = from?.closest('summary')?.closest('details') ?? from?.closest('button[aria-expanded]')?.closest<HTMLElement>('[data-fold]');
  if (!box || !moves()) return;
  const was = box.getBoundingClientRect().height;
  requestAnimationFrame(() => {
    if (!box.isConnected || !moves()) return;
    folding.get(box)?.cancel();
    const now = box.getBoundingClientRect().height;
    if (Math.abs(now - was) < 1) return;
    const clip = { overflow: 'clip', overflowClipMargin: '8px' };
    folding.set(box, play(box, [{ height: `${was}px`, ...clip }, { height: `${now}px`, ...clip }], 180));
  });
}

const shown = (el: Element): boolean => {
  if (!el.getClientRects().length) return false;
  const folded = (el.matches('details') ? el.parentElement : el)?.closest('details:not([open])');
  return !folded || !!el.closest('summary');
};

function overlay(className: string): HTMLElement {
  const el = document.createElement('span');
  el.className = className;
  el.setAttribute('aria-hidden', 'true');
  return el;
}

interface Box { x: number; y: number; w: number; h: number }
const travelling = new WeakMap<Element, { ink: HTMLElement; animation: Animation }>();

function selected(el: Element): boolean {
  return SELECTED.some((name) => { const value = el.getAttribute(name); return value === 'true' || value === 'page'; });
}

export function followSelection(): Attachment<HTMLElement> {
  return fromAction((root: HTMLElement) => {
    const observer = new MutationObserver((changes) => {
      if (!moves()) return;
      const lost = new Map<Element, Element>();
      const won = new Map<Element, Element>();
      for (const { target } of changes as (MutationRecord & { target: Element })[]) {
        const group = target.closest('.ui-segmented, nav, [role="tablist"]');
        if (group) (selected(target) ? won : lost).set(group, target);
      }
      for (const [group, to] of won) {
        const from = lost.get(group);
        if (from?.isConnected && shown(from) && shown(to)) travel(group as HTMLElement, from, to);
      }
    });
    observer.observe(root, { subtree: true, attributes: true, attributeFilter: SELECTED });
    return { destroy: () => observer.disconnect() };
  });
}

function travel(group: HTMLElement, from: Element, to: Element): void {
  const frame = group.getBoundingClientRect();
  const boxOf = (el: Element): Box => {
    const r = el.getBoundingClientRect();
    return { x: r.left - frame.left - group.clientLeft + group.scrollLeft, y: r.top - frame.top - group.clientTop + group.scrollTop, w: r.width, h: r.height };
  };
  const current = travelling.get(group);
  const a = boxOf(current?.ink ?? from);
  current?.animation.cancel();
  current?.ink.remove();
  const b = boxOf(to);
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  const mid: Box = { x, y, w: Math.max(a.x + a.w, b.x + b.w) - x, h: Math.max(a.y + a.h, b.y + b.h) - y };
  const inLine = Math.abs(a.x - b.x) < 2 || Math.abs(a.y - b.y) < 2;
  const css = (box: Box): Keyframe => ({ transform: `translate(${box.x}px, ${box.y}px)`, width: `${box.w}px`, height: `${box.h}px` });
  const ink = overlay('ink-travel');
  group.append(ink);
  group.dataset.inkMoving = '';
  to.setAttribute('data-ink-to', '');
  const animation = play(ink, [{ ...css(a), easing: 'cubic-bezier(0.3, 0, 0.2, 1)' }, ...(inLine ? [{ ...css(mid), offset: 0.42, easing: OUT }] : []), css(b)], 240, { fill: 'both', easing: 'linear' }, () => {
    ink.remove();
    to.removeAttribute('data-ink-to');
    if (travelling.get(group)?.ink !== ink) return;
    travelling.delete(group);
    delete group.dataset.inkMoving;
  });
  travelling.set(group, { ink, animation });
}

const panelsIn = (root: Element): HTMLElement[] =>
  [...root.querySelectorAll<HTMLElement>(PANEL)].filter((el) => shown(el) && !el.parentElement?.closest(PANEL) && el.getBoundingClientRect().top < innerHeight);

function railHeight(panel: HTMLElement): number {
  return Math.min(48, Math.max(4, panel.querySelector<HTMLElement>(RAIL)?.offsetHeight || 32));
}

// A panel on its way shows placeholder rows: a blank reads as "no data".
function cover(pane: HTMLElement, panels: HTMLElement[], railDraws: boolean): void {
  const items = panels.slice(0, 6).map((panel, i) => {
    const box = panel.getBoundingClientRect();
    const rail = railHeight(panel);
    const seen = Math.max(rail + 1, Math.min(box.height, innerHeight - box.top));
    const sheet = overlay('ink-cover');
    sheet.style.setProperty('--ink-rail', `${rail}px`);
    const delay = i * 40;
    const shape = (x: string, y: number): Keyframe => ({ clipPath: `polygon(${x} 0, 100% 0, 100% 100%, 0 100%, 0 ${y}px, ${x} ${y}px)` });
    pane.append(sheet);
    if (railDraws) {
      play(sheet, [{ ...shape('0%', rail), easing: OUT }, { ...shape('100%', rail), offset: 0.38, easing: OUT }, shape('100%', seen)], 260, { delay, easing: 'linear' }, () => sheet.remove());
    } else {
      const ms = Math.min(340, 130 + seen * 0.35);
      const edge = overlay('ink-edge');
      sheet.append(edge);
      play(sheet, [shape('100%', rail), shape('100%', seen)], ms, { delay, easing: 'linear' }, () => sheet.remove());
      play(edge, [{ transform: `translateY(${rail}px)` }, { transform: `translateY(${seen}px)` }], ms, { delay, easing: 'linear' });
    }
    return { panel, sheet };
  });
  if (!items.length) return;
  pane.dataset.inkPane = '';
  const follow = () => {
    const live = items.filter(({ sheet }) => sheet.isConnected);
    if (!live.length) { if (!pane.querySelector(':scope > .ink-cover')) delete pane.dataset.inkPane; return; }
    const frame = pane.getBoundingClientRect();
    for (const { panel, sheet } of live) {
      const box = panel.getBoundingClientRect();
      if (!panel.isConnected || !box.width) { sheet.remove(); continue; }
      Object.assign(sheet.style, { left: `${box.left - frame.left}px`, top: `${box.top - frame.top}px`, right: `${frame.right - box.right}px`, height: `${box.height}px` });
    }
    requestAnimationFrame(follow);
  };
  follow();
}

function drawData(root: Element): void {
  const inSight = (el: Element) => shown(el) && el.getBoundingClientRect().top < innerHeight;
  [...root.querySelectorAll<SVGPolylineElement>('svg.spark polyline, svg.sparkline polyline')].filter((line) => inSight(line.ownerSVGElement!)).slice(0, 30).forEach((line, i) => {
    const length = line.getTotalLength();
    const delay = 120 + i * 14;
    play(line, [{ strokeDasharray: length, strokeDashoffset: length }, { strokeDasharray: length, strokeDashoffset: 0 }], 260, { delay, easing: IN_OUT });
    const end = line.parentElement?.querySelector('circle');
    if (end) play(end, [{ opacity: 0 }, { opacity: 0, offset: 0.85 }, { opacity: 1 }], 280, { delay, easing: 'linear' });
  });
  [...root.querySelectorAll('.lbar > *, .ui-meter .fill, .sbar > *')].filter(inSight).slice(0, 40).forEach((bar, i) =>
    play(bar, [{ transform: 'scaleX(0)', transformOrigin: '0 0' }, { transform: 'none', transformOrigin: '0 0' }], 240, { delay: 120 + i * 6 }));
  [...root.querySelectorAll('.wbar')].filter(inSight).forEach((bar) =>
    play(bar, [{ transform: 'scaleY(0)', transformOrigin: '0 100%' }, { transform: 'none', transformOrigin: '0 100%' }], 260, { delay: 120 }));
}

/** A chart the visitor just asked for draws from its first day to its last. */
export const drawChart: Attachment<SVGElement> = (chart) => {
  if (moves()) play(chart, [{ clipPath: 'inset(-10% 100% -10% 0)' }, { clipPath: 'inset(-10% 0 -10% 0)' }], 260, { easing: IN_OUT });
};

function decodeTitle(pane: Element): void {
  const title = pane.querySelector<HTMLElement>('.view-header h2');
  if (!title || !shown(title) || title.hasAttribute('aria-label')) return;
  title.setAttribute('aria-label', title.textContent?.trim() ?? '');
  const cancel = decodePage(title, 220);
  const settle = () => { clearTimeout(timer); settlers.delete(settle); cancel(); title.removeAttribute('aria-label'); };
  const timer = setTimeout(settle, 260);
  settlers.add(settle);
}

export function enterView(pane: HTMLElement | null | undefined, first: boolean): void {
  settle(false);
  if (!pane || !moves()) return;
  if (!first) { play(pane, [{ opacity: 0.35 }, { opacity: 1 }], 130); return; }
  decodeTitle(pane);
  cover(pane, panelsIn(pane), true);
  drawData(pane);
}

const landed = new WeakSet<Element>();

// `once` names the panel a placeholder stands for when every recalculation
// brings it back: prices land there once, not after each filter.
export function awaitData(once?: string): Attachment<HTMLElement> {
  return fromAction((node: HTMLElement) => {
    const panel = node.closest<HTMLElement>(PANEL);
    const pane = node.closest<HTMLElement>('.view-pane, main.landing');
    const main = node.closest<HTMLElement>('main');
    const named = node.matches('.rail') ? node : node.querySelector<HTMLElement>('[role="status"]');
    let line: HTMLElement | null = null;
    const timer = setTimeout(() => {
      if (!moves() || !named) return;
      line = overlay('ink-wait');
      (panel?.querySelector<HTMLElement>(RAIL) ?? named).append(line);
    }, LONG_WAIT_MS);
    return {
      destroy() {
        clearTimeout(timer);
        line?.remove();
        void tick().then(() => land(panel, pane, main, once));
      },
    };
  });
}

function land(panel: HTMLElement | null, held: HTMLElement | null, main: HTMLElement | null, once?: string): void {
  if (!moves()) return;
  const own = panel?.isConnected ? panel : null;
  const pane = held?.isConnected ? held : held?.dataset.view ? main?.querySelector<HTMLElement>(`.view-pane[data-view="${held.dataset.view}"]`) : null;
  if (!pane?.isConnected || !shown(pane)) return;
  if (!own && pane.matches('main') && pane.querySelector(':scope > [role="alert"]')) return;
  if (once) { if (landed.has(pane)) return; landed.add(pane); }
  const arrived = (own ? [own] : panelsIn(pane)).filter((el) => (!once || el.matches(once)) && el.querySelector('tbody tr') && !el.querySelector('[role="alert"], .pending, .loading-rows'));
  if (!arrived.length) return;
  settle(false);
  cover(pane, arrived, false);
  drawData(pane);
}

export function rowGlide() {
  let old: Map<HTMLElement, number> | null = null;
  const rows = (body: HTMLElement) => [...body.children] as HTMLElement[];
  return {
    before(body: HTMLElement | undefined): void {
      old = body && moves() && shown(body) ? new Map(rows(body).map((row) => [row, row.offsetTop])) : null;
    },
    after(body: HTMLElement | undefined): void {
      const was = old;
      old = null;
      if (!body || !was) return;
      const list = rows(body);
      if (list.length === was.size && list.every((row, i) => [...was.keys()][i] === row)) return;
      const top = body.getBoundingClientRect().top - (list[0]?.offsetTop ?? 0);
      const ground = getComputedStyle(document.documentElement).getPropertyValue('--panel');
      for (const row of list) {
        const now = row.offsetTop;
        const then = was.get(row);
        const inView = (y: number) => top + y < innerHeight && top + y > -60;
        if (then == null) { if (inView(now)) play(row, [{ opacity: 0 }, { opacity: 1 }], 150); }
          else if (Math.abs(then - now) > 1 && (inView(then) || inView(now))) play(row, [{ transform: `translateY(${then - now}px)`, backgroundColor: ground }, { transform: 'none', backgroundColor: ground }], 240);
      }
    },
  };
}

const NUMBERS = '.ui-totals .v, .nav-item .badge:not(.when, .here), .results td.col-owned, .results td.col-sell_score, .results td.col-potential_plat';

export type Figures = Map<Element, string>;
/** Just the numbers: "6 / sell ~6" and "6 / sell 6" are the same quantity. */
const figure = (el: Element): string => (el.textContent?.replace(/,/g, '').match(/[-−]?\d+(?:\.\d+)?/g) ?? []).join(' ');
export function readFigures(root: Element | undefined): Figures {
  return new Map([...(root?.querySelectorAll(NUMBERS) ?? [])].map((el) => [el, figure(el)]));
}

function roll(el: Element, delay: number): void {
  let cancel = () => {};
  const settle = () => { clearTimeout(start); clearTimeout(stop); settlers.delete(settle); cancel(); };
  const start = setTimeout(() => { cancel = decodePage(el, 280, 20, (node) => /\d/.test(node.nodeValue ?? ''), /\d/); }, delay);
  const stop = setTimeout(settle, delay + 340);
  settlers.add(settle);
}

/** The New Year fireworks: one run over the finished screen. Returns its stop. */
export function celebrate(canvas: HTMLCanvasElement): () => void {
  if (!moves()) return () => {};
  let stop = () => {};
  const settle = () => { settlers.delete(settle); stop(); };
  settlers.add(settle);
  stop = fireworks(canvas, () => settlers.delete(settle));
  return settle;
}

export function sweepScan(root: HTMLElement | undefined, before: Figures): void {
  if (!root || !moves()) return;
  const changed = [...readFigures(root)].filter(([el, now]) => now && before.get(el) && before.get(el) !== now && shown(el)).map(([el]) => el);
  const main = root.querySelector<HTMLElement>('main');
  if (!changed.length || !main) return;
  settle(false);
  const box = main.getBoundingClientRect();
  const ms = 520;
  const line = overlay('ink-scan');
  Object.assign(line.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px` });
  const dots = overlay('ink-dots');
  Object.assign(dots.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${main.clientWidth}px`, height: `${box.height}px` });
  document.body.append(line);
  main.prepend(dots);
  play(line, [{ transform: 'none' }, { transform: `translateY(${box.height}px)` }], ms, { easing: 'linear' }, () => line.remove());
  play(dots, [{ maskPosition: '0 -200px' }, { maskPosition: `0 ${box.height}px` }], ms + 160, { easing: 'linear' }, () => dots.remove());
  const style = getComputedStyle(document.documentElement);
  const ink = { backgroundColor: style.getPropertyValue('--ink-bar'), color: style.getPropertyValue('--on-ink') };
  for (const el of changed) {
    const y = el.getBoundingClientRect().top;
    if (y > innerHeight || y < 0) continue;
    const delay = Math.min(1, Math.max(0, (y - box.top) / box.height)) * ms;
    roll(el, delay);
    play(el, [{}, { ...ink, offset: 0.02 }, { ...ink, offset: 0.35 }, {}], 900, { delay, easing: 'ease-out', fill: 'none' });
  }
}

export function stampReceipts(root: Element | undefined, slugs: Iterable<string>): void {
  if (!root || !moves()) return;
  const sent = new Set(slugs);
  for (const row of root.querySelectorAll<HTMLElement>('.picks tr.receipt')) {
    const panel = row.closest<HTMLElement>('.wrap');
    if (!panel || !shown(row) || !sent.has(row.dataset.reportItem ?? '')) continue;
    const frame = panel.getBoundingClientRect();
    const box = row.getBoundingClientRect();
    const ink = overlay('ink-stamp');
    Object.assign(ink.style, { top: `${box.top - frame.top - panel.clientTop}px`, height: `${box.height}px` });
    panel.dataset.inkStamped = '';
    panel.append(ink);
    play(ink, [{ clipPath: 'inset(0 100% 0 0)', easing: IN_OUT }, { clipPath: 'inset(0 0 0 0)', offset: 0.4, easing: IN_OUT }, { clipPath: 'inset(0 0 0 100%)' }], 430, { fill: 'both', easing: 'linear' }, () => {
      ink.remove();
      if (!panel.querySelector('.ink-stamp')) delete panel.dataset.inkStamped;
    });
  }
}
