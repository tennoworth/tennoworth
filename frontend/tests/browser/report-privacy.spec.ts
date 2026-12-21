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

async function scan(page: Page, label: string, found: Record<string, unknown>) {
  // Read the view from top to bottom, so rows below the fold count too.
  for (let y = 0; y < 8; y += 1) {
    const result = await leaks(page);
    if (result.textLeaks.length || result.pictureLeaks.length) found[`${label} @${y}`] = result;
    const moved = await page.evaluate(() => { const w = document.getElementById('workspace'); if (!w) return false; const before = w.scrollTop; w.scrollTop += w.clientHeight * 0.8; return w.scrollTop !== before; });
    if (!moved) break;
  }
}

test('no sample name or owned count reaches a report, on any desktop view', async ({ page }) => {
  test.slow();
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample=long-history');
  await expect(page.locator('.shell')).toBeVisible();
  const found: Record<string, unknown> = {};
  const views = await page.locator('.sidebar nav button, .sidebar .nav-item').evaluateAll((buttons) => buttons.map((b) => (b.getAttribute('aria-label') || b.textContent || '').replace(/\s*\d+\s*$/, '').trim()).filter(Boolean));
  expect(views).toEqual(expect.arrayContaining(['Sell', 'Trade Session', 'Ledger', 'Rivens', 'Notifications']));
  for (const view of [...new Set(views)]) {
    await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${view}\\b`) }).first().click();
    await page.waitForTimeout(400);
    if (view === 'Rivens') {
      await page.getByRole('button', { name: /^Comps/ }).first().click();
      await page.waitForTimeout(400);
    }
    await scan(page, view, found);
  }
  expect(found).toEqual({});
});

test('buyer names in Compare buyers never reach a report', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample=buyers');
  await expect(page.locator('.shell')).toBeVisible();
  await page.locator('.sidebar').getByRole('button', { name: /^Trade Session\b/ }).first().click();
  await page.getByRole('button', { name: /Compare buyers/ }).first().click();
  const buyers = page.locator('table').filter({ has: page.getByRole('columnheader', { name: 'Buyer' }) }).locator('tbody tr');
  await expect(buyers.first()).toBeVisible();
  const names = await buyers.locator('td:first-child').allInnerTexts();
  const leaked = await page.evaluate(async (names) => {
    const path = '/src/features/report/report.ts';
    const report = (await import(/* @vite-ignore */ path)) as typeof import('../../src/features/report/report');
    const texts = report.collectRegions(document.body, { w: innerWidth, h: innerHeight }).flatMap((r) => [r.name, ...r.facts.filter((f) => !f.private).map((f) => f.value)]);
    const cells = Array.from(document.querySelectorAll('td')).filter((td) => names.includes((td.textContent ?? '').trim()));
    return { text: texts.filter((t) => names.some((n) => n && t.includes(n))), shown: cells.filter((td) => !report.isPrivate(td)).map((td) => td.textContent) };
  }, names.map((n) => n.trim()));
  expect(leaked).toEqual({ text: [], shown: [] });
});
