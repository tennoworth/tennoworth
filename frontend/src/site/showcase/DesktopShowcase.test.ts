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
});
