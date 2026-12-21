import { flushSync } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { attachTo, reactiveBox } from '../dev/testing/controller-test-root.svelte';
import { PULSE_MS, pulseCenter, resolveFrame, shimmer, sparksAt, sweepCenter, type ShimmerParams } from './shimmer';

afterEach(() => { vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe('resolveFrame', () => {
  it('draws nothing when off, even mid-pass', () => {
    expect(resolveFrame('off', 3, 100, false)).toEqual({ kind: 'off' });
  });

  it('keeps a quiet sweep at rest', () => {
    expect(resolveFrame('idle', 3, null, false)).toEqual({ kind: 'idle', center: sweepCenter(3) });
    expect(resolveFrame('idle', 3, PULSE_MS / 2, false).kind).toBe('pulse');
  });

  it('reduces every moving state to lit edges under reduced motion', () => {
    expect(resolveFrame('idle', 3, null, true)).toEqual({ kind: 'settled' });
    expect(resolveFrame('live', 3, null, true)).toEqual({ kind: 'settled' });
    expect(resolveFrame('settled', 3, 100, true)).toEqual({ kind: 'settled' });
  });

  it('runs one pass after a pulse, then shows the requested mode', () => {
    expect(resolveFrame('settled', 3, 0, false).kind).toBe('pulse');
    expect(resolveFrame('settled', 3, PULSE_MS - 1, false).kind).toBe('pulse');
    expect(resolveFrame('settled', 3, PULSE_MS, false)).toEqual({ kind: 'settled' });
    expect(resolveFrame('live', 3, PULSE_MS + 1, false)).toEqual({ kind: 'live', center: sweepCenter(3) });
  });
});

describe('light position', () => {
  it('keeps the wide light inside the field and returns every 28 seconds', () => {
    for (let t = 0; t < 60; t += 0.25) {
      const c = sweepCenter(t);
      expect(c).toBeGreaterThanOrEqual(0.12 - 1e-9);
      expect(c).toBeLessThanOrEqual(0.88 + 1e-9);
    }
    const period = (2 * Math.PI) / 0.2244;
    expect(sweepCenter(5 + period)).toBeCloseTo(sweepCenter(5), 9);
  });

  it('crosses the whole field once per pulse', () => {
    expect(pulseCenter(0)).toBeLessThan(0);
    expect(pulseCenter(PULSE_MS)).toBeGreaterThan(1);
    expect(pulseCenter(PULSE_MS / 2)).toBeGreaterThan(pulseCenter(PULSE_MS / 4));
  });
});

describe('sparksAt', () => {
  it('stays sparse and inside the field', () => {
    const w = 640;
    const h = 40;
    for (const t of [0, 7.5, 123.4]) {
      const sparks = sparksAt(w, h, t);
      expect(sparks.length).toBeLessThanOrEqual(Math.ceil(w / 96 + 2) * Math.ceil(h / 28 + 2));
      for (const s of sparks) {
        expect(s.x).toBeGreaterThanOrEqual(0);
        expect(s.x).toBeLessThanOrEqual(w);
        expect(s.y).toBeGreaterThanOrEqual(0);
        expect(s.y).toBeLessThanOrEqual(h);
        expect(s.alpha).toBeGreaterThanOrEqual(0);
        expect(s.alpha).toBeLessThanOrEqual(1);
      }
    }
    expect(sparksAt(w, h, 7.5)).toEqual(sparksAt(w, h, 7.5));
  });

  it('draws nothing in an empty field', () => {
    expect(sparksAt(0, 0, 4)).toEqual([]);
  });
});

describe('shimmer on a field', () => {
  it('adds nothing to a field that never shimmers', () => {
    const node = document.createElement('span');
    const params = reactiveBox<ShimmerParams>({ mode: 'off' });
    const detach = attachTo(node, shimmer(() => params.value));
    params.value = { mode: 'off', pulse: 1 };
    flushSync();
    expect(node.querySelector('canvas')).toBeNull();
    detach();
  });

  it('stays inert where canvas drawing is unavailable', () => {
    const node = document.createElement('span');
    const detach = attachTo(node, shimmer(() => ({ mode: 'live', sparks: true })));
    expect(node.querySelector('canvas')).toBeNull();
    detach();
  });

  it('keeps one canvas while the mode and the pulse change, and removes it at the end', () => {
    vi.stubGlobal('ResizeObserver', class { observe() {} disconnect() {} });
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue({ clearRect() {} } as unknown as CanvasRenderingContext2D);
    const node = document.createElement('span');
    const params = reactiveBox<ShimmerParams>({ mode: 'idle', pulse: 0 });
    const detach = attachTo(node, shimmer(() => params.value));
    const canvas = node.querySelector('canvas');
    expect(canvas).not.toBeNull();
    for (const next of [{ mode: 'live', pulse: 0 }, { mode: 'live', pulse: 1 }, { mode: 'idle', pulse: 1 }] as const) {
      params.value = next;
      flushSync();
      expect(node.querySelector('canvas')).toBe(canvas);
    }
    detach();
    expect(node.querySelector('canvas')).toBeNull();
  });
});
