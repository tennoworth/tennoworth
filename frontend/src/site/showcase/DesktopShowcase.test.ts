import { afterEach, describe, expect, it } from 'vitest';
import { readFileSync } from 'node:fs';
import { cleanup, fireEvent, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import DesktopShowcase from './DesktopShowcase.svelte';

afterEach(cleanup);

function readmeLinuxCommand(): string {
  const readme = readFileSync('../README.md', 'utf8');
  const linux = readme.slice(readme.indexOf('### Linux'), readme.indexOf('Both builds update themselves'));
  const block = linux.match(/```bash\n([\s\S]*?)\n```/)?.[1];
  if (!block) throw new Error('README Linux install block not found');
  return block;
}

describe('DesktopShowcase', () => {
  it('copies the README signed Linux install command byte-for-byte', async () => {
    const { container } = render(DesktopShowcase);
    await fireEvent.click(screen.getByRole('tab', { name: 'Linux' }));
    expect(container.querySelector('#panel-install pre.snippet code')?.textContent).toBe(readmeLinuxCommand());
  });

  it('describes the signed checksum list in the verify copy', async () => {
    const { container } = render(DesktopShowcase);
    await fireEvent.click(screen.getByRole('tab', { name: 'Linux' }));
    const verify = screen.getByRole('heading', { name: 'Verify' }).nextElementSibling?.textContent ?? '';
    expect(verify).toContain('from 0.10.112 on');
    expect(verify).toContain('SHA256SUMS');
    expect(verify).toContain('SHA256SUMS.minisig');
    expect(verify).not.toContain('.sha256 file');
    expect(container.querySelector('#panel-install pre.snippet code')?.textContent).toContain('SHA256SUMS.minisig');
  });

  it('marks the same median-priced rows the search results just marked', () => {
    const row = (slug: string, avg: number, vol: number) => ({
      slug, name: slug, avg, vol, deltaPct: null, median90: avg, lowSell: avg, topBuy: 0, ratio: 0, ducats: null,
      owned: 1, score: 10, potential: avg,
    });
    const { container } = render(DesktopShowcase, { props: { rows: [row('quiet', 40, 0), row('busy', 12, 30)] } });
    expect([...container.querySelectorAll('.handoff-table .median-avg')].map((m) => m.textContent)).toEqual(['40p*, 90-day median: no trade in the last 48 hours']);
    expect(container.textContent).toContain('* 90-day median: no trade in the last 48 hours');
  });
});
