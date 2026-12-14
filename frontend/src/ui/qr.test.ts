// The code must scan back to exactly the link it was made for: decode the
// rendered SVG's own path, not the encoder's matrix.
import { describe, it, expect, afterEach } from 'vitest';
import { render, cleanup } from '@testing-library/svelte';
import jsQR from 'jsqr';
import QrCode from './QrCode.svelte';
import { qrPath } from './qr';

afterEach(cleanup);

/** Rasterise the path's unit squares, `scale` pixels per module, light ground. */
function rasterise(size: number, d: string, scale = 6) {
  const width = size * scale;
  const pixels = new Uint8ClampedArray(width * width * 4).fill(255);
  for (const [, x, y] of d.matchAll(/M(\d+) (\d+)h1v1h-1z/g)) {
    for (let py = Number(y) * scale; py < (Number(y) + 1) * scale; py++)
      for (let px = Number(x) * scale; px < (Number(x) + 1) * scale; px++) {
        const i = (py * width + px) * 4;
        pixels[i] = pixels[i + 1] = pixels[i + 2] = 0;
      }
  }
  return { pixels, width };
}

describe('QrCode', () => {
  it('renders a code that scans back to the exact link', () => {
    const link = 'https://warframe.market/items/ash_prime_set';
    const { container } = render(QrCode, { props: { text: link, label: 'Open on your phone' } });
    const svg = container.querySelector('svg')!;
    expect(svg.getAttribute('aria-label')).toBe('Open on your phone');
    const size = Number(svg.getAttribute('viewBox')!.split(' ')[2]);
    const { pixels, width } = rasterise(size, svg.querySelector('path')!.getAttribute('d')!);
    expect(jsQR(pixels, width, width)?.data).toBe(link);
  });

  it('keeps a four-module quiet zone around the code', () => {
    const { size, d } = qrPath('https://warframe.market/items/ash_prime_set');
    const modules = [...d.matchAll(/M(\d+) (\d+)/g)].map(([, x, y]) => [Number(x), Number(y)]);
    expect(Math.min(...modules.flat())).toBe(4);
    expect(Math.max(...modules.flat())).toBe(size - 5);
  });
});
