import { describe, expect, it } from 'vitest';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { desktopDropsSiteFiles, SITE_ONLY_PUBLIC } from '../vite.config';

const publicDir = join(__dirname, '..', 'public');

async function build(outDirName: string): Promise<string> {
  const root = await mkdtemp(join(tmpdir(), 'site-files-'));
  const outDir = join(root, outDirName);
  for (const path of [...SITE_ONLY_PUBLIC, 'fonts']) await mkdir(join(outDir, path), { recursive: true });
  await writeFile(join(outDir, 'index.html'), '<!doctype html>');
  const plugin = desktopDropsSiteFiles() as unknown as {
    configResolved(config: { root: string; build: { outDir: string } }): void;
    closeBundle(): Promise<void>;
  };
  plugin.configResolved({ root, build: { outDir: outDirName } });
  await plugin.closeBundle();
  return outDir;
}

describe('desktop build output', () => {
  it('names only files public/ still carries', () => {
    for (const path of SITE_ONLY_PUBLIC) expect(existsSync(join(publicDir, path)), path).toBe(true);
  });

  it('leaves the website-only files out of the desktop app', async () => {
    const out = await build('dist-desktop');
    for (const path of SITE_ONLY_PUBLIC) expect(existsSync(join(out, path)), path).toBe(false);
    expect(existsSync(join(out, 'index.html'))).toBe(true);
    expect(existsSync(join(out, 'fonts'))).toBe(true);
  });

  it('keeps them in the website build', async () => {
    const out = await build('dist');
    for (const path of SITE_ONLY_PUBLIC) expect(existsSync(join(out, path)), path).toBe(true);
  });
});
