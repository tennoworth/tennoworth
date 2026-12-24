import { fromAction, type Attachment } from 'svelte/attachments';
import { tick } from 'svelte';
import { decodePage } from './decode';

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
  return () => { settleMotion(); on = false; delete document.documentElement.dataset.motion; };
}

function moves(): boolean {
  if (!on || document.hidden || typeof Element.prototype.animate !== 'function') return false;
  return !matchMedia('(prefers-reduced-motion: reduce)').matches && !matchMedia('(forced-colors: active)').matches;
}

export function settleMotion(): void {
  for (const [animation, end] of [...running]) { animation.finish(); end(); }
  for (const settle of [...settlers]) settle();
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
        const group = target.closest('.ui-segmented, nav');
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
  const css = (box: Box): Keyframe => ({ transform: `translate(${box.x}px, ${box.y}px)`, width: `${box.w}px`, height: `${box.h}px` });
  const ink = overlay('ink-travel');
  group.append(ink);
  group.dataset.inkMoving = '';
  to.setAttribute('data-ink-to', '');
  const animation = play(ink, [{ ...css(a), easing: 'cubic-bezier(0.3, 0, 0.2, 1)' }, { ...css(mid), offset: 0.42, easing: OUT }, css(b)], 240, { fill: 'both', easing: 'linear' }, () => {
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
function backing(pane: HTMLElement, panel: HTMLElement, rail: number): HTMLElement {
  const frame = pane.getBoundingClientRect();
  const box = panel.getBoundingClientRect();
  const el = overlay('ink-backing');
  Object.assign(el.style, { left: `${box.left - frame.left + pane.scrollLeft}px`, top: `${box.top - frame.top + pane.scrollTop}px`, width: `${box.width}px`, height: `${box.height}px` });
  el.style.setProperty('--ink-rail', `${rail}px`);
  pane.append(el);
  return el;
}

function uncover(pane: HTMLElement, panels: HTMLElement[], railDraws: boolean): void {
  pane.dataset.inkPane = '';
  let left = panels.length;
  panels.slice(0, 6).forEach((panel, i) => {
    const box = panel.getBoundingClientRect();
    const rail = railHeight(panel);
    const seen = Math.max(rail + 1, Math.min(box.height, innerHeight - box.top));
    const under = backing(pane, panel, rail);
    const delay = i * 40;
    const hidden = `inset(0 -8px ${box.height - rail}px 0)`;
    const open = `inset(0 -8px ${seen >= box.height ? -8 : box.height - seen}px 0)`;
    const frames: Keyframe[] = railDraws
      ? [{ clipPath: `inset(0 100% ${box.height - rail}px 0)`, easing: OUT }, { clipPath: hidden, offset: 0.38, easing: OUT }, { clipPath: open }]
      : [{ clipPath: hidden }, { clipPath: open }];
    const ms = railDraws ? 260 : Math.min(340, 130 + seen * 0.35);
    if (!railDraws) {
      const edge = overlay('ink-edge');
      Object.assign(edge.style, { left: under.style.left, top: under.style.top, width: under.style.width });
      pane.append(edge);
      play(edge, [{ transform: `translateY(${rail}px)` }, { transform: `translateY(${seen}px)` }], ms, { delay, easing: 'linear' }, () => edge.remove());
    }
    play(panel, frames, ms, { delay, easing: 'linear' }, () => { under.remove(); if (--left === 0) delete pane.dataset.inkPane; });
  });
  left = Math.min(left, 6);
  if (!left) delete pane.dataset.inkPane;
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
  settleMotion();
  if (!pane || !moves()) return;
  if (!first) { play(pane, [{ opacity: 0.35 }, { opacity: 1 }], 130); return; }
  decodeTitle(pane);
  uncover(pane, panelsIn(pane), true);
  drawData(pane);
}

const landed = new WeakSet<Element>();

// `once` names the panel a placeholder stands for when every recalculation
// brings it back: prices land there once, not after each filter.
export function awaitData(once?: string): Attachment<HTMLElement> {
  return fromAction((node: HTMLElement) => {
    const panel = node.closest<HTMLElement>(PANEL);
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
        void tick().then(() => land(panel, main, once));
      },
    };
  });
}

function land(panel: HTMLElement | null, main: HTMLElement | null, once?: string): void {
  if (!moves()) return;
  const own = panel?.isConnected ? panel : null;
  const pane = own?.closest<HTMLElement>('.view-pane') ?? [...(main?.querySelectorAll<HTMLElement>('.view-pane') ?? [])].find(shown);
  if (!pane?.isConnected || !shown(pane)) return;
  if (once) { if (landed.has(pane)) return; landed.add(pane); }
  const arrived = (own ? [own] : panelsIn(pane)).filter((el) => (!once || el.matches(once)) && el.querySelector('tbody tr') && !el.querySelector('[role="alert"], .pending, .loading-rows'));
  if (!arrived.length) return;
  settleMotion();
  uncover(pane, arrived, false);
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

export function sweepScan(root: HTMLElement | undefined, before: Figures): void {
  if (!root || !moves()) return;
  const changed = [...readFigures(root)].filter(([el, now]) => now && before.get(el) && before.get(el) !== now && shown(el)).map(([el]) => el);
  const main = root.querySelector<HTMLElement>('main');
  if (!changed.length || !main) return;
  settleMotion();
  const box = main.getBoundingClientRect();
  const ms = 520;
  const line = overlay('ink-scan');
  Object.assign(line.style, { left: `${box.left}px`, top: `${box.top}px`, width: `${box.width}px` });
  const dots = overlay('ink-dots');
  document.body.append(line, dots);
  play(line, [{ transform: 'none' }, { transform: `translateY(${box.height}px)` }], ms, { easing: 'linear' }, () => line.remove());
  play(dots, [{ maskPosition: '0 -200px' }, { maskPosition: `0 ${box.bottom}px` }], ms + 160, { easing: 'linear' }, () => dots.remove());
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
