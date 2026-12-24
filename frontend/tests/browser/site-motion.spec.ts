// The hosted site's share of the motion: prices land behind one line, choices
// carry the ink, and words that were readable at first paint are never covered.
import { expect, test, type Page } from '@playwright/test';

const OVERLAYS = ['ink-travel', 'ink-cover', 'ink-edge', 'ink-stamp', 'ink-scan', 'ink-dots', 'ink-wait'];

async function open(page: Page, delay = 0) {
  await page.addInitScript((names) => {
    const w = window as any;
    w.inkSeen = [];
    w.shift = 0;
    new MutationObserver((changes) => {
      for (const change of changes) for (const node of change.addedNodes) {
        const name = names.find((n: string) => node instanceof Element && node.classList.contains(n));
        if (name) w.inkSeen.push(name);
      }
    }).observe(document, { subtree: true, childList: true });
  }, OVERLAYS);
  if (delay) await page.route(/\/market\.json/, async (route) => { await new Promise((done) => setTimeout(done, delay)); await route.continue(); });
  await page.goto('/');
}
const seen = (page: Page): Promise<string[]> => page.evaluate(() => (window as any).inkSeen);
const forget = (page: Page) => page.evaluate(() => { (window as any).inkSeen = []; });
const leftovers = (page: Page) => page.evaluate((names) => document.querySelectorAll([...names.map((n) => `.${n}`), '[data-ink-pane]', '[data-ink-moving]', '[data-ink-to]'].join()).length, OVERLAYS);
const ready = (page: Page) => expect(page.locator('.movers tbody tr').first()).toBeVisible({ timeout: 20_000 });

test('a slow price load runs one line, then the prices are uncovered', async ({ page }) => {
  await open(page, 1500);
  await expect(page.locator('.loading-rows .ink-wait')).toHaveCount(1);
  await ready(page);
  await expect.poll(() => seen(page)).toContain('ink-edge');
  await expect.poll(() => leftovers(page)).toBe(0);
});

test('the search box works while the prices are being uncovered', async ({ page }) => {
  await open(page);
  await ready(page);
  await page.locator('#item-search').fill('prime');
  await expect(page.locator('table.results tbody tr').first()).toBeVisible();
  await expect.poll(() => leftovers(page)).toBe(0);
});

test('the desktop demo carries the ink to the chosen view', async ({ page }) => {
  await open(page);
  await ready(page);
  await expect.poll(() => leftovers(page)).toBe(0);
  await forget(page);
  const tabs = page.getByRole('tablist', { name: 'Desktop app surfaces' }).getByRole('tab');
  await tabs.nth(3).click();
  await expect(tabs.nth(3)).toHaveAttribute('aria-selected', 'true');
  expect(await seen(page)).toEqual(['ink-travel']);
  await expect.poll(() => leftovers(page)).toBe(0);
});

test('a failed load shows its message without a sweep', async ({ page }) => {
  await page.route(/\/market\.json/, (route) => route.abort());
  await open(page);
  await expect(page.getByText("Couldn't load the market snapshot", { exact: false })).toBeVisible();
  await expect.poll(() => leftovers(page)).toBe(0);
  expect(await seen(page)).not.toContain('ink-edge');
});

test('reduced motion plays none of it on the site', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, 1000);
  await ready(page);
  await page.getByRole('tablist', { name: 'Desktop app surfaces' }).getByRole('tab').nth(3).click();
  await page.waitForTimeout(300);
  expect(await seen(page)).toEqual([]);
});
