import { expect, test, type Page } from '@playwright/test';

// SECURITY.md promises that a report leaves out other players' names and how
// much the player owns or earned. This walks the sample's views and checks the
// report's own region and fact reading against the sample's names and counts.

const NAMES = ['Sample trading partner with a long name', 'Sample seller', 'Spliced listing owner'];
const COUNTS = /\b\d+ owned\b|×\d+(?![.\d])|\byou hold\b/i;

async function leaks(page: Page) {
  return page.evaluate(async ({ names, counts }) => {
    const path = '/src/features/report/report.ts';
    const report = (await import(/* @vite-ignore */ path)) as typeof import('../../src/features/report/report');
    const viewport = { w: innerWidth, h: innerHeight };
    const texts = report.collectRegions(document.body, viewport).flatMap((r) => [r.name, ...r.facts.filter((f) => !f.private).flatMap((f) => [f.key, f.value])]);
    const counted = new RegExp(counts.source, counts.flags);
    const textLeaks = texts.filter((text) => names.some((n) => text.includes(n)) || counted.test(text));
    // Every element showing a name or a count sits under a blacked-out element.
    const shown = Array.from(document.querySelectorAll('body *')).filter((el) => {
      if (report.isPrivate(el) || el.closest('dialog.report-review, dialog.report-point, script, style')) return false;
      const own = Array.from(el.childNodes).filter((n) => n.nodeType === Node.TEXT_NODE).map((n) => n.textContent ?? '').join('');
      return el.getClientRects().length > 0 && (names.some((n) => own.includes(n)) || counted.test(own));
    });
    return { textLeaks, pictureLeaks: shown.map((el) => `${el.tagName.toLowerCase()}.${el.className}: ${el.textContent?.trim().slice(0, 80)}`) };
  }, { names: NAMES, counts: { source: COUNTS.source, flags: COUNTS.flags } });
}

async function open(page: Page, view: string) {
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}\\b`) }).first().click();
  await page.waitForTimeout(400);
}

test('no sample name or owned count reaches a report, on any desktop view', async ({ page }) => {
  test.slow();
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample=long-history');
  await expect(page.locator('.shell')).toBeVisible();
  const found: Record<string, unknown> = {};
  for (const view of ['Sell', 'Trade Session', 'Set picks', 'Relics', 'Rivens', 'Baro', 'My orders', 'Price watches', 'Ledger']) {
    await open(page, view);
    if (view === 'Rivens') {
      const comps = page.getByRole('button', { name: /^Comps/ }).first();
      if (await comps.count()) { await comps.click(); await page.waitForTimeout(400); }
    }
    if (view === 'Trade Session') {
      const compare = page.getByRole('button', { name: /Compare buyers/ }).first();
      if (await compare.count()) { await compare.click(); await page.waitForTimeout(400); }
    }
    // Scroll through the view so rows below the fold are read too.
    for (let y = 0; y < 6; y += 1) {
      const result = await leaks(page);
      if (result.textLeaks.length || result.pictureLeaks.length) found[`${view} @${y}`] = result;
      const moved = await page.evaluate(() => { const w = document.getElementById('workspace'); if (!w) return false; const before = w.scrollTop; w.scrollTop += w.clientHeight * 0.8; return w.scrollTop !== before; });
      if (!moved) break;
    }
  }
  expect(found).toEqual({});
});
