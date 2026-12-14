import { tick } from 'svelte';

export function scramble(text: string, progress: number, frame: number): string {
  const chars = [...text];
  const pool = chars.filter((c) => c.trim());
  if (progress >= 1 || !pool.length) return text;
  const settled = Math.floor(chars.length * Math.max(0, progress));
  return chars.map((c, i) => (i < settled || !c.trim() ? c : pool[(i * 7 + frame) % pool.length])).join('');
}

export function decodePage(root: Element, ms: number, limit = 400, only: (node: Text) => boolean = () => true): () => void {
  if (ms <= 0) return () => {};
  const walker = textWalker(root, only);
  const nodes: { node: Text; text: string; written: string }[] = [];
  for (let node = walker.nextNode(); node && nodes.length < limit; node = walker.nextNode()) {
    nodes.push({ node: node as Text, text: node.nodeValue ?? '', written: node.nodeValue ?? '' });
  }
  const start = performance.now();
  let raf = 0;
  const step = (now: number) => {
    const progress = Math.min(1, (now - start) / ms);
    const frame = Math.floor(now / 40);
    for (const entry of nodes) {
      if (entry.node.nodeValue !== entry.written) continue;
      entry.written = scramble(entry.text, progress, frame);
      entry.node.nodeValue = entry.written;
    }
    if (progress < 1) raf = requestAnimationFrame(step);
  };
  raf = requestAnimationFrame(step);
  return () => {
    cancelAnimationFrame(raf);
    for (const entry of nodes) if (entry.node.nodeValue === entry.written) entry.node.nodeValue = entry.text;
  };
}

function textWalker(root: Element, only: (node: Text) => boolean = () => true): TreeWalker {
  return document.createTreeWalker(root, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => (node.nodeValue?.trim() && !node.parentElement?.closest('[aria-hidden="true"], [data-no-decode], script, style, input, textarea') && only(node as Text) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT),
  });
}

let decoding: (() => void) | null = null;

export async function decodeChange(root: Element | null, ms: number, change: () => Promise<void>): Promise<void> {
  decoding?.();
  decoding = null;
  const before = new WeakMap<Text, string>();
  if (root && ms > 0) {
    const walker = textWalker(root);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) before.set(node as Text, node.nodeValue ?? '');
  }
  await change();
  await tick();
  if (root) decoding = decodePage(root, ms, 400, (node) => before.get(node) !== node.nodeValue);
}
