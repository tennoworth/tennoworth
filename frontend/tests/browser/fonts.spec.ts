import { expect, test, type Page } from '@playwright/test';
import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

const LOCALES = resolve(import.meta.dirname, '../../src/i18n/locales');
// Drawn by the reader's own system fonts: Plex has no Japanese, Korean,
// Chinese or Thai here.
const SYSTEM_SCRIPT = /[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}\p{Script=Thai}\u3000-\u303f\u30fb\u30fc\uff00-\uffef]/u;

function catalogCharacters(): string {
  const seen = new Set<string>();
  for (const file of readdirSync(LOCALES).filter(name => name.endsWith('.po'))) {
    let translated = false;
    for (const line of readFileSync(join(LOCALES, file), 'utf8').split('\n')) {
      if (/^(msgid|msgctxt|#)/.test(line)) translated = false;
      if (line.startsWith('msgstr')) translated = true;
      if (!translated) continue;
      const text = line.match(/"(.*)"\s*$/)?.[1] ?? '';
      for (const char of text) if (char.trim() && !SYSTEM_SCRIPT.test(char)) seen.add(char);
    }
  }
  return [...seen].sort().join('');
}

async function platformFonts(page: Page, selector: string) {
  const session = await page.context().newCDPSession(page);
  await session.send('DOM.enable');
  await session.send('CSS.enable');
  const { root } = await session.send('DOM.getDocument');
  const { nodeId } = await session.send('DOM.querySelector', { nodeId: root.nodeId, selector });
  return (await session.send('CSS.getPlatformFontsForNode', { nodeId })).fonts;
}

test('every translated character outside the East Asian scripts is drawn in Plex', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'Only Chromium names the font behind each glyph');
  await page.goto('/?styleguide');
  const characters = catalogCharacters();
  for (const sample of ['A', 'ż', 'ğ', 'Ж', 'ї', '→', '≥', 'Δ', '⚠', '✓']) expect(characters + 'A').toContain(sample);
  for (const [token, weights] of [['--font-body', [400, 700]], ['--font-ui', [400, 700]], ['--font-mono', [400, 600]]] as const) {
    for (const weight of weights) {
      await page.evaluate(({ characters, token, weight }) => {
        const probe = document.querySelector('#font-probe') ?? document.body.appendChild(Object.assign(document.createElement('p'), { id: 'font-probe' }));
        // Spaced apart, so no pair joins into one glyph.
        probe.textContent = [...characters].join(' ');
        probe.setAttribute('style', `font-family: var(${token}); font-weight: ${weight}`);
      }, { characters, token, weight });
      await expect.poll(async () => (await platformFonts(page, '#font-probe')).filter(font => !font.isCustomFont).map(font => `${font.familyName}: ${font.glyphCount}`), `${token} ${weight}`).toEqual([]);
    }
  }
  const widths = await page.evaluate(() => {
    const probe = document.querySelector<HTMLElement>('#font-probe')!;
    probe.style.display = 'inline-block';
    probe.textContent = 'Priority';
    return ['--font-body', '--font-ui'].map(token => { probe.style.fontFamily = `var(${token})`; return probe.getBoundingClientRect().width; });
  });
  expect(widths[1] / widths[0]).toBeLessThan(0.93);
});

test('Japanese, Korean and Chinese each ask for their own faces', async ({ page }) => {
  await page.goto('/?styleguide');
  const stacks = await page.evaluate(() => ['en', 'ja', 'ko', 'zh-Hans', 'zh-Hant'].map(lang => {
    document.documentElement.lang = lang;
    return getComputedStyle(document.body).fontFamily;
  }));
  expect(new Set(stacks).size).toBe(5);
  for (const [index, face] of [[1, 'Noto Sans CJK JP'], [2, 'Noto Sans CJK KR'], [3, 'Noto Sans CJK SC'], [4, 'Noto Sans CJK TC']] as const) {
    expect(stacks[index].indexOf(face)).toBeGreaterThan(-1);
    expect(stacks[index].indexOf(face)).toBeLessThan(stacks[index].indexOf('system-ui'));
  }
});
