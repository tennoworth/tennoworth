import { afterEach, describe, expect, it } from 'bun:test';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { bodyProblems, checkedBody, findAttribution } from './check-attribution';
import { currentPullRequest } from './lib/pull-request';

describe('findAttribution', () => {
  it('refuses tool co-author trailers and generated-with lines', () => {
    expect(findAttribution('fix: x\n\nCo-Authored-By: Claude Opus <noreply@anthropic.com>')).toEqual(['tool co-author trailer']);
    expect(findAttribution('feat: y\n\nco-authored-by: GitHub Copilot <copilot@github.com>')).toEqual(['tool co-author trailer']);
    expect(findAttribution('Summary\n\n🤖 Generated with [Claude Code](https://claude.com/claude-code)'))
      .toEqual(['generated-with line', 'assistant link', 'assistant marker']);
  });

  it('accepts human co-authors and prose about the product', () => {
    expect(findAttribution('fix: x\n\nCo-Authored-By: Ana Silva <ana@example.com>')).toEqual([]);
    expect(findAttribution('docs: explain how the AI advisor proxy was removed')).toEqual([]);
    expect(findAttribution('chore: generated bindings from Rust types')).toEqual([]);
  });
});

describe('checkedBody', () => {
  it('skips only the release notes Dependabot quotes', () => {
    expect(checkedBody({ user: { login: 'dependabot[bot]' }, body: 'notes' })).toBe('');
    expect(checkedBody({ user: { login: 'someone' }, body: 'notes' })).toBe('notes');
    expect(checkedBody({ user: { login: 'someone' }, body: null })).toBe('');
  });
});

describe('bodyProblems', () => {
  const saved = { event: process.env.GITHUB_EVENT_PATH, token: process.env.GITHUB_TOKEN };
  const dir = mkdtempSync(join(tmpdir(), 'attribution-'));
  const marked = 'Generated with Claude Code';
  const event = (body: string) => {
    const path = join(dir, 'event.json');
    writeFileSync(path, JSON.stringify({ pull_request: { number: 7, body }, repository: { full_name: 'a/b' } }));
    process.env.GITHUB_EVENT_PATH = path;
    process.env.GITHUB_TOKEN = 'fixture';
  };
  const live = (body: string) => () => currentPullRequest(() => async () => ({ number: 7, body }));

  afterEach(() => {
    for (const [name, value] of [['GITHUB_EVENT_PATH', saved.event], ['GITHUB_TOKEN', saved.token]] as const) {
      if (value === undefined) delete process.env[name]; else process.env[name] = value;
    }
    rmSync(join(dir, 'event.json'), { force: true });
  });

  it('judges the body as it is now, not the one that started the run', async () => {
    event(marked);
    expect(await bodyProblems(live('Fixed.'))).toEqual([]);
    event('Clean.');
    expect(await bodyProblems(live(marked))).toEqual(['pull request body: generated-with line']);
  });

  it('refuses to pass on a pull request it cannot read', async () => {
    event('Clean.');
    delete process.env.GITHUB_TOKEN;
    await expect(bodyProblems()).rejects.toThrow('GITHUB_TOKEN');
  });
});
