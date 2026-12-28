import { expect, test, type Page } from '@playwright/test';
import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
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

test('every translated character outside the East Asian scripts is drawn in our own fonts', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'Only Chromium names the font behind each glyph');
  await page.goto('/?styleguide');
  const characters = catalogCharacters();
  for (const sample of ['A', 'ż', 'ğ', 'Ж', 'ї', '→', '≥', 'Δ', '⚠', '✓']) expect(characters + 'A').toContain(sample);
  for (const [token, weights] of [['--font-body', [400, 700]], ['--font-ui', [400, 700]], ['--font-mono', [400, 600]]] as const) {
    for (const weight of weights) {
      await page.evaluate(({ characters, token, weight }) => {
        const probe = document.querySelector('#font-probe') ?? document.body.appendChild(Object.assign(document.createElement('p'), { id: 'font-probe' }));
        probe.textContent = [...characters].join(' ');
        probe.setAttribute('style', `font-family: var(${token}); font-weight: ${weight}`);
      }, { characters, token, weight });
      await expect.poll(async () => (await platformFonts(page, '#font-probe')).filter(font => !font.isCustomFont).map(font => `${font.familyName}: ${font.glyphCount}`), `${token} ${weight}`).toEqual([]);
    }
  }
});

test('labels are drawn narrower than body text', async ({ page }) => {
  await page.goto('/?styleguide');
  const widths = await page.evaluate(async () => {
    const probe = document.body.appendChild(Object.assign(document.createElement('span'), { textContent: 'Priority' }));
    probe.style.display = 'inline-block';
    await document.fonts.ready;
    return ['--font-body', '--font-ui'].map(token => { probe.style.fontFamily = `var(${token})`; return probe.getBoundingClientRect().width; });
  });
  expect(widths[1] / widths[0]).toBeLessThan(0.93);
  expect(await page.evaluate(() => ['TennoWorth Sans', 'TennoWorth Sans Condensed'].every(face => document.fonts.check(`16px "${face}"`, 'P')))).toBe(true);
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

test('text keeps its sharp edges on every main surface', async ({ playwright, browserName, baseURL }, testInfo) => {
  test.skip(browserName !== 'chromium' || process.platform !== 'linux', 'Reads the choice from the Linux font configuration');
  const config = testInfo.outputPath('fonts.conf');
  writeFileSync(config, `<?xml version="1.0"?><!DOCTYPE fontconfig SYSTEM "fonts.dtd"><fontconfig><include>/etc/fonts/fonts.conf</include>
    ${['pattern', 'font'].map(target => `<match target="${target}"><edit name="antialias" mode="assign" binding="strong"><bool>true</bool></edit><edit name="rgba" mode="assign" binding="strong"><const>rgb</const></edit></match>`).join('')}</fontconfig>`);
  const browser = await playwright.chromium.launch({ args: ['--enable-lcd-text'], env: { ...process.env as Record<string, string>, FONTCONFIG_FILE: config } });
  try {
    for (const [height, deviceScaleFactor, season] of [[880, 1], [768, 1], [768, 1.5], [880, 1, '&season'], [768, 1.5, '&season']] as const) {
    const page = await browser.newPage({ baseURL, viewport: { width: 1360, height }, deviceScaleFactor, reducedMotion: season ? 'no-preference' : 'reduce' });
    const surfaces = {
      '/?preview-desktop&sample': ['main.workspace h2', 'aside.sidebar .nav-item', '.scroll tbody tr'],
      '/': ['.statement', '.scroll tbody tr'],
    };
    for (const [route, selectors] of Object.entries(surfaces)) {
      if (season && !route.includes('preview-desktop')) continue;
      await page.goto(route + (season ?? ''));
      if (season) await expect(page.locator('canvas.snowfall')).toBeVisible();
      for (const selector of selectors) {
        const text = page.locator(selector).filter({ visible: true }).first();
        await expect(text).toBeVisible();
        await page.addStyleTag({ content: '*, *::before, *::after { color: #ddd !important; border-color: #222 !important; box-shadow: none !important; } img, svg, canvas:not(.snowfall) { visibility: hidden; } .snowfall { opacity: .01; } html[data-look] { --bg: #222 !important; --panel: #222 !important; --panel-2: #222 !important; --rail-bg: #222 !important; --row-selected: #222 !important; --ink-bar: #222 !important; --dot: transparent !important; --col-key: transparent !important; --col-key-head: #222 !important; }' });
        await expect.poll(async () => page.evaluate(async picture => {
          const image = new Image();
          image.src = `data:image/png;base64,${picture}`;
          await image.decode();
          const canvas = Object.assign(document.createElement('canvas'), { width: image.width, height: image.height });
          const context = canvas.getContext('2d')!;
          context.drawImage(image, 0, 0);
          const { data } = context.getImageData(0, 0, canvas.width, canvas.height);
          let coloured = 0;
          for (let i = 0; i < data.length; i += 4) {
            const channels = [data[i], data[i + 1], data[i + 2]];
            if (Math.max(...channels) - Math.min(...channels) > 24) coloured++;
          }
          return coloured;
        }, (await text.screenshot()).toString('base64')), `${route} ${selector} ${height}px at ${deviceScaleFactor}${season ?? ''}`).toBeGreaterThan(10);
      }
    }
    await page.close();
    }
  } finally {
    await browser.close();
  }
});
