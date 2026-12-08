import { expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { debianNotices, nativeSection, vcpkgNotices } from './third-party-notices';

function tree(files: Record<string, string>): string {
  const root = mkdtempSync(join(tmpdir(), 'notices-'));
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return root;
}

test('vcpkg ports give their copyright, helper ports none', () => {
  const share = tree({
    'tesseract/copyright': 'Apache',
    'leptonica/copyright': 'Leptonica',
    'vcpkg-cmake/copyright': 'MIT',
    'zlib/usage': 'no copyright here',
  });
  expect(vcpkgNotices(share)).toEqual([{ name: 'leptonica', text: 'Leptonica' }, { name: 'tesseract', text: 'Apache' }]);
});

test('bundled libraries resolve to one notice per package, and orphans are named', () => {
  const libs = tree({ 'libtesseract.so.5': '', 'libleptonica.so.6.0.0': '', 'gstreamer-1.0/libgstcoreelements.so': '', 'libmystery.so.1': '', 'README': '' });
  const docs = tree({ 'libtesseract5/copyright': 'T', 'liblept5/copyright': 'L', 'gstreamer1.0-plugins-base/copyright': 'G' });
  const owners: Record<string, string> = {
    'libtesseract.so.5': 'libtesseract5', 'libleptonica.so.6.0.0': 'liblept5', 'libgstcoreelements.so': 'gstreamer1.0-plugins-base',
  };
  const { notices, unowned } = debianNotices(libs, (file) => owners[file] ?? null, docs);
  expect(notices.map((n) => n.name)).toEqual(['gstreamer1.0-plugins-base', 'liblept5', 'libtesseract5']);
  expect(unowned).toEqual(['libmystery.so.1']);
});

test('an empty native section adds nothing', () => {
  expect(nativeSection('Native', [])).toBe('');
  expect(nativeSection('Native', [{ name: 'zlib', text: 'Z\n\n' }])).toContain('zlib\n\nZ\n');
});
