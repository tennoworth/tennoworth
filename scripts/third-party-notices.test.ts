import { expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { debianNotices, debianSection, nativeSection, runtimeNotice, sourceOffer, vcpkgNotices } from './third-party-notices';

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
  const docs = tree({
    'libtesseract5/copyright': 'T, see /usr/share/common-licenses/Apache-2.0.',
    'liblept5/copyright': 'L',
    'gstreamer1.0-plugins-base/copyright': 'G: /usr/share/common-licenses/LGPL-2.1, /usr/share/common-licenses/GPL-2+ and /usr/share/common-licenses/.',
  });
  const common = tree({ 'LGPL-2.1': 'GNU LESSER', 'Apache-2.0': 'APACHE', 'GPL-3': 'unused' });
  const owners: Record<string, string> = {
    'libtesseract.so.5': 'libtesseract5', 'libleptonica.so.6.0.0': 'liblept5', 'libgstcoreelements.so': 'gstreamer1.0-plugins-base',
    'libmystery.so.1': 'libgone1',
  };
  const sources: Record<string, string> = { libtesseract5: 'tesseract 5.3.4-1build5', liblept5: 'leptonlib 1.82.0-3build4' };
  const result = debianNotices(libs, (file) => owners[file] ?? null, docs, common, (pkg) => sources[pkg] ?? null);
  const { notices, licences, sources: offered, unowned, unsourced, missingTexts } = result;
  // A missing notice or a missing source stops the release; a missing
  // licence text only warns.
  const section = debianSection(result);
  expect(section.errors).toEqual([
    expect.stringContaining('libgone1'),
    'gstreamer1.0-plugins-base: no source package found to offer',
  ]);
  expect(section.warnings).toHaveLength(2);
  expect(unsourced).toEqual(['gstreamer1.0-plugins-base']);
  expect(debianSection({ ...result, unowned: [], unsourced: [] }).errors).toEqual([]);
  expect(notices.map((n) => n.name)).toEqual(['gstreamer1.0-plugins-base', 'liblept5', 'libtesseract5']);
  // Each referenced licence once, and only those referenced.
  expect(licences).toEqual([{ name: 'Apache-2.0', text: 'APACHE' }, { name: 'LGPL-2.1', text: 'GNU LESSER' }]);
  // A package whose copyright file is missing is reported, not dropped.
  // A package whose copyright file is missing is reported, not dropped.
  expect(unowned).toEqual([expect.stringContaining('libgone1')]);
  // A licence text that is missing or not a file is reported, not read.
  expect(missingTexts).toEqual(['common-licenses/', 'common-licenses/GPL-2+']);
  expect(offered).toEqual(['leptonlib 1.82.0-3build4', 'tesseract 5.3.4-1build5']);
  expect(sourceOffer(offered)).toContain('https://launchpad.net/ubuntu/+source/leptonlib/1.82.0-3build4');
  expect(sourceOffer([])).toBe('');
});

test('takes the runtime statement from the runtime binary', () => {
  const statement = 'This executable contains code from\n  * libfuse, licensed under the terms of\n    LGPL2\nfor information on how to obtain and build the source code';
  const commit = 'https://github.com/AppImage/type2-runtime/commit/fedfad5';
  const binary = new Uint8Array([0x7f, 0x45, 0x4c, 0x46, 0, 1, ...new TextEncoder().encode(statement), 0, ...new TextEncoder().encode(commit), 0, 2]);
  const notice = runtimeNotice(binary, true)!;
  expect(notice).toContain('* libfuse, licensed under the terms of');
  expect(notice).toContain(commit);
  expect(notice).toContain('whose full text is above');
  // Without the Debian section above, the text is pointed at instead.
  expect(runtimeNotice(binary, false)).toContain('lgpl-2.1.txt');
  expect(runtimeNotice(new Uint8Array([0x7f, 0x45, 0x4c, 0x46]), true)).toBeNull();
});

test('an empty native section adds nothing', () => {
  expect(nativeSection('Native', [])).toBe('');
  expect(nativeSection('Native', [{ name: 'zlib', text: 'Z\n\n' }])).toContain('zlib\n\nZ\n');
});
