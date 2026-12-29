import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { applies, changesUi, hasEvidence, missingEvidence } from './check-ui-evidence';

const pr = { number: 7, user: { login: 'author' }, base: { ref: 'develop' }, body: 'Text.' };
const image = '![after](https://github.com/user-attachments/assets/abc)';
const by = (login: string, body: string) => ({ user: { login }, body });

/** Serves files and comments the way GitHub does, 100 to a page. */
function github(files: string[], comments: unknown[] = []) {
  const asked: string[] = [];
  const get = async (path: string) => {
    asked.push(path);
    const page = Number(new URL(path, 'https://x').searchParams.get('page'));
    const all = path.includes('/files') ? files.map((filename) => ({ filename })) : comments;
    return all.slice((page - 1) * 100, page * 100);
  };
  return { get, asked };
}

describe('changesUi', () => {
  test('matches shipped components and styles only', () => {
    expect(changesUi('frontend/src/features/sell/Sell.svelte')).toBe(true);
    expect(changesUi('frontend/src/app.css')).toBe(true);
    expect(changesUi('frontend/src/dev/Styleguide.svelte')).toBe(false);
    expect(changesUi('frontend/src/admin/Admin.svelte')).toBe(false);
    expect(changesUi('frontend/src/domain/sell.ts')).toBe(false);
    expect(changesUi('docs/app.css')).toBe(false);
  });
});

describe('hasEvidence', () => {
  test('accepts an image in the body or in the author\'s comment', () => {
    expect(hasEvidence({ ...pr, body: image }, [])).toBe(true);
    expect(hasEvidence({ ...pr, body: '<img width="300" src="https://x/y.png">' }, [])).toBe(true);
    expect(hasEvidence(pr, [by('author', image)])).toBe(true);
  });

  test('accepts another account\'s comment only from ui-compare', () => {
    expect(hasEvidence(pr, [by('reviewer', `This looks broken ${image}`)])).toBe(false);
    expect(hasEvidence(pr, [by('reviewer', `### UI before / after\n\n${image}`)])).toBe(true);
  });

  test('accepts a reason, not an empty or commented-out one', () => {
    expect(hasEvidence({ ...pr, body: 'x\n\nNo images: only an event handler changed.' }, [])).toBe(true);
    expect(hasEvidence({ ...pr, body: 'No images:\n\n## Not checked' }, [])).toBe(false);
    expect(hasEvidence({ ...pr, body: '**No images:**' }, [])).toBe(false);
    expect(hasEvidence({ ...pr, body: '<!-- No images: reason -->' }, [])).toBe(false);
    expect(hasEvidence({ ...pr, body: null }, [])).toBe(false);
  });

  test('reads past code that quotes comment or image markup', () => {
    expect(hasEvidence({ ...pr, body: 'Strips `<!--` now.\n\nNo images: `Sell.svelte` only.' }, [])).toBe(true);
    expect(hasEvidence({ ...pr, body: 'Write `![a](https://x/y.png)`.' }, [])).toBe(false);
  });

  test('is not satisfied by the untouched template', () => {
    const body = readFileSync(new URL('../.github/pull_request_template.md', import.meta.url), 'utf8');
    expect(hasEvidence({ ...pr, body }, [])).toBe(false);
  });

  test('knows the heading ui-compare writes', () => {
    const source = readFileSync(new URL('../frontend/scripts/ui-compare.ts', import.meta.url), 'utf8');
    const heading = source.match(/`(### [^`]+)`,/)?.[1];
    expect(heading).toBeDefined();
    expect(hasEvidence(pr, [by('reviewer', `${heading}\n${image}`)])).toBe(true);
  });
});

describe('missingEvidence', () => {
  test('waits for a draft to be ready and leaves promotions to their parts', () => {
    expect(applies(pr)).toBe(true);
    expect(applies({ ...pr, draft: true })).toBe(false);
    expect(applies({ ...pr, base: { ref: 'main' } })).toBe(false);
    expect(applies({ ...pr, base: { ref: 'feat/parent' } })).toBe(false);
  });

  test('finds a component past the first page of files', async () => {
    const files = [...Array.from({ length: 100 }, (_, i) => `rust/${i}.rs`), 'frontend/src/app.css'];
    expect(await missingEvidence(pr, github(files).get)).toEqual(['frontend/src/app.css']);
  });

  test('finds an image past the first page of comments', async () => {
    const comments = [...Array.from({ length: 100 }, () => by('author', 'ok')), by('author', image)];
    expect(await missingEvidence(pr, github(['frontend/src/app.css'], comments).get)).toEqual([]);
  });

  test('asks for nothing when no component or style changed', async () => {
    const { get, asked } = github(['rust/a.rs']);
    expect(await missingEvidence(pr, get)).toEqual([]);
    expect(asked).toHaveLength(1);
  });

  test('fails when GitHub cannot be read', async () => {
    const get = async () => { throw new Error('HTTP 502'); };
    await expect(missingEvidence(pr, get)).rejects.toThrow('HTTP 502');
  });
});
