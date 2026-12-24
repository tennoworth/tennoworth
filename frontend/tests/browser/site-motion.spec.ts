// The hosted site's share of the motion: prices land behind one line and choices
// carry the ink. tests/public/ holds the prerendered pages to theirs.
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
// A slow runner can spend a whole quarter-second animation between two frames.
const stretch = (page: Page) => page.addInitScript(() => {
  const animate = Element.prototype.animate;
  Element.prototype.animate = function (frames, options) {
    const o = options as KeyframeAnimationOptions;
    return animate.call(this, frames, { ...o, duration: Number(o.duration) * 4, delay: (o.delay ?? 0) * 4 });
  };
});
const ready = (page: Page) => expect(page.locator('.movers tbody tr').first()).toBeVisible({ timeout: 20_000 });

test('a slow price load runs one line, then the prices are uncovered', async ({ page }) => {
  await open(page, 1500);
  await expect(page.locator('.loading-rows .ink-wait')).toHaveCount(1);
  await ready(page);
  await expect.poll(() => seen(page)).toContain('ink-edge');
  await expect.poll(() => leftovers(page)).toBe(0);
});

test('the prices under a cover take the click', async ({ page }) => {
  await stretch(page);
  await open(page);
  const hits = await page.evaluate(async () => {
    while (!document.querySelector('.ink-cover')) await new Promise(requestAnimationFrame);
    const covers = [...document.querySelectorAll('.ink-cover')].map((el) => el.getBoundingClientRect());
    return [...document.querySelectorAll('.movers tbody a')].flatMap((el) => {
      const box = el.getBoundingClientRect();
      const x = box.left + box.width / 2, y = box.top + box.height / 2;
      if (!covers.some((c) => x > c.left && x < c.right && y > c.top + 60 && y < c.bottom && y < innerHeight)) return [];
      return [!document.elementFromPoint(x, y)?.closest('.ink-cover')];
    });
  });
  expect(hits.length).toBeGreaterThan(0);
  expect(hits).not.toContain(false);
});

test('on a phone the ink crosses wrapped tabs without flooding the strip', async ({ page }) => {
  await stretch(page);
  await page.setViewportSize({ width: 390, height: 800 });
  await open(page);
  await ready(page);
  await expect.poll(() => leftovers(page)).toBe(0);
  const share = await page.evaluate(async () => {
    const strip = document.querySelector<HTMLElement>('[aria-label="Desktop app surfaces"]')!;
    const tabs = strip.querySelectorAll<HTMLElement>('[role=tab]');
    strip.scrollIntoView();
    tabs[tabs.length - 1].click();
    let most = 0;
    for (let i = 0; i < 90 && (i < 5 || strip.querySelector('.ink-travel')); i++) {
      await new Promise(requestAnimationFrame);
      const ink = strip.querySelector('.ink-travel')?.getBoundingClientRect();
      if (ink) most = Math.max(most, ink.height / strip.getBoundingClientRect().height);
    }
    return most;
  });
  expect(share).toBeGreaterThan(0);
  expect(share).toBeLessThan(0.6);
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
