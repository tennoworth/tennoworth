import { test, expect, type Page } from '@playwright/test';
import { storedSettings } from './stored-settings';

const OLD_PLAYER = JSON.stringify({ first_seen: new Date(2026, 5, 1).getTime(), launches: 30, prompts: { 'sharing-level-v1': { asks: 1, done: true } } });
const JUST_ASKED = JSON.stringify({ first_seen: new Date(2026, 5, 1).getTime(), launches: 30, last_ask: new Date(2026, 11, 27).getTime(), prompts: { 'sharing-level-v1': { asks: 1, done: true, last_ask: new Date(2026, 11, 27).getTime() } } });
const boxes = (page: Page) => page.evaluate(() => [...document.querySelectorAll('main.workspace .view-header, main.workspace .wrap')].filter((el) => el.getClientRects().length).map((el) => { const r = el.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(Math.round).join(); }));
const inked = (page: Page) => page.evaluate(() => {
  const sky = document.querySelector<HTMLCanvasElement>('canvas.sky');
  if (!sky?.width) return 0;
  return sky.getContext('2d')!.getImageData(0, 0, sky.width, sky.height).data.filter((value, i) => i % 4 === 3 && value).length;
});
async function open(page: Page, now: Date, query = '&season', prompts = OLD_PLAYER) {
  await storedSettings(page, { prompts });
  await page.clock.install({ time: now });
  await page.goto(`/?preview-desktop&sample${query}`);
  await expect(page.locator('main.workspace .wrap.picks')).toBeVisible();
}

for (const mode of ['light', 'dark'] as const) test(`the seasonal look moves nothing and takes no click ${mode}`, async ({ page }) => {
  await page.emulateMedia({ colorScheme: mode });
  await page.setViewportSize({ width: 1360, height: 880 });
  await open(page, new Date(2026, 11, 28, 12));
  await expect(page.locator('.lights')).toHaveCount(1);
  await page.waitForLoadState('networkidle');
  const festive = await boxes(page);
  const panel = (await page.locator('main.workspace .wrap.picks').boundingBox())!;
  const above = { x: panel.x, y: panel.y - 8, width: 200, height: 7 };
  await page.addStyleTag({ content: '.snowfall { visibility: hidden; }' });
  const strip = () => page.screenshot({ clip: above, animations: 'disabled' });
  const season = (on: boolean) => page.locator('.shell').evaluate((el, value) => el.toggleAttribute('data-season', value), on);
  await page.waitForTimeout(600);
  const snowy = await strip();
  await season(false);
  const bare = await strip();
  await season(true);
  expect(snowy.equals(bare)).toBe(false);
  expect(snowy.equals(await strip())).toBe(true);
  expect(await page.evaluate(() => { const r = document.querySelector('.lights')!.getBoundingClientRect(); return document.elementFromPoint(r.x + 40, r.y + 5)?.closest('.lights'); })).toBeNull();
  await page.locator('.nav-item', { hasText: 'Settings' }).click();
  const choice = page.locator('.ui-setting-row', { hasText: 'Seasonal look' }).getByRole('checkbox');
  await expect(choice).toBeChecked();
  await choice.uncheck();
  await expect(page.locator('.lights')).toHaveCount(0);
  await page.locator('.nav-item', { hasText: 'Sell' }).first().click();
  await expect.poll(() => boxes(page)).toEqual(festive);
});

test('the lights show under the status strip and hang from the top of the page', async ({ page }) => {
  await page.setViewportSize({ width: 1360, height: 600 });
  await open(page, new Date(2026, 11, 28, 12));
  await page.addStyleTag({ content: '.snowfall { visibility: hidden; }' });
  const main = (await page.locator('main.workspace').boundingBox())!;
  const strip = () => page.screenshot({ clip: { x: main.x, y: main.y, width: 400, height: 12 }, animations: 'disabled' });
  const lit = await strip();
  await page.locator('.lights').evaluate((el) => { (el as HTMLElement).style.visibility = 'hidden'; });
  expect((await strip()).equals(lit)).toBe(false);
  await page.locator('.lights').evaluate((el) => { (el as HTMLElement).style.visibility = ''; });
  await page.locator('main.workspace').evaluate((el) => { el.scrollTop = 200; });
  await expect(page.locator('.lights')).not.toBeInViewport();
});

test('a panel under snow keeps its keyboard focus ring', async ({ page }) => {
  await open(page, new Date(2026, 11, 28, 12));
  const table = page.getByRole('region', { name: 'Inventory allocation' });
  await page.locator('summary:visible', { hasText: 'Quantity details' }).first().click();
  await expect(table).toBeVisible();
  await table.focus();
  await page.keyboard.press('Shift+Tab');
  await page.keyboard.press('Tab');
  await expect(table).toBeFocused();
  expect(await table.evaluate((el) => getComputedStyle(el).outlineWidth)).toBe('2px');
});

test('the seasonal look keeps to its dates', async ({ page }) => {
  await open(page, new Date(2026, 6, 1, 12));
  await expect(page.locator('.lights')).toHaveCount(0);
});

for (const size of [{ width: 1360, height: 880 }, { width: 1200, height: 480 }, { width: 700, height: 800 }]) test(`midnight counts down and greets inside the window ${size.width}x${size.height}`, async ({ page }) => {
  await page.setViewportSize(size);
  await open(page, new Date(2026, 11, 31, 23, 58));
  await page.clock.pauseAt(new Date(2026, 11, 31, 23, 59, 30));
  const card = page.getByRole('complementary', { name: 'New Year' });
  await expect(card).toHaveCount(0);
  await page.clock.runFor(21_000);
  await expect(card).toContainText(/2027 in 0:0\d/);
  const before = await boxes(page);
  const focused = await page.evaluate(() => document.activeElement?.tagName);
  await page.clock.runFor(10_000);
  await expect(card).toContainText('Happy New Year, Tenno');
  await expect(card.getByRole('link', { name: 'Ways to support' })).toHaveAttribute('href', 'https://tennoworth.app/support/');
  expect(await boxes(page)).toEqual(before);
  expect(await page.evaluate(() => document.activeElement?.tagName)).toBe(focused);
  const box = (await card.boundingBox())!;
  expect(box.x >= 0 && box.y >= 0 && box.x + box.width <= size.width && box.y + box.height <= size.height).toBe(true);
  await expect.poll(async () => { await page.clock.runFor(300); return inked(page); }).toBeGreaterThan(0);
  await page.clock.runFor(9_000);
  expect(await inked(page)).toBe(0);
  await card.getByRole('button', { name: 'Not this year' }).click();
  await expect(card).toHaveCount(0);
  await expect(page.getByRole('region', { name: 'Support TennoWorth' })).toHaveCount(0);
});

test('the greeting carries the support note days after another question', async ({ page }) => {
  await open(page, new Date(2026, 11, 31, 23, 59, 55), '&season', JUST_ASKED);
  await page.clock.runFor(6_000);
  await expect(page.getByRole('complementary', { name: 'New Year' }).getByRole('link', { name: 'Ways to support' })).toBeVisible();
});

test('reduced motion greets without fireworks', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, new Date(2026, 11, 31, 23, 59, 55));
  await page.clock.runFor(6_000);
  await expect(page.getByRole('complementary', { name: 'New Year' })).toContainText('Happy New Year');
  await page.clock.runFor(1_000);
  expect(await inked(page)).toBe(0);
});

test('the yearly note keeps its actions under the text', async ({ page }) => {
  for (const size of [{ width: 1360, height: 880 }, { width: 1200, height: 600 }, { width: 480, height: 800 }]) {
    await page.setViewportSize(size);
    if (page.url() === 'about:blank') await open(page, new Date(2027, 0, 9, 12), '');
    const note = page.getByRole('region', { name: 'Support TennoWorth' });
    await expect(note).toBeVisible();
    await expect.poll(() => note.evaluate((el) => {
      const text = el.querySelector('p')!.getBoundingClientRect();
      const first = [...el.querySelectorAll('a')].find((link) => link.textContent!.includes('Ways to support'))!.getBoundingClientRect();
      return first.y >= text.bottom && Math.abs(first.x - text.x) < 2;
    })).toBe(true);
  }
});

const snowed = (page: Page) => page.evaluate(() => {
  const canvas = document.querySelector<HTMLCanvasElement>('canvas.snowfall')!;
  return canvas.width && canvas.height ? canvas.toDataURL() : '';
});

test('snow falls on open ground only, and only while the window has focus', async ({ page }) => {
  await page.setViewportSize({ width: 1360, height: 880 });
  await open(page, new Date(2026, 11, 28, 12));
  const first = await snowed(page);
  await expect.poll(async () => { await page.clock.runFor(500); return (await snowed(page)) !== first; }).toBe(true);
  const landed = () => page.evaluate(() => {
    const canvas = document.querySelector<HTMLCanvasElement>('canvas.snowfall')!;
    const main = document.querySelector('main.workspace')!.getBoundingClientRect();
    const sky = canvas.getBoundingClientRect();
    const pen = canvas.getContext('2d')!;
    const flakes = (box: DOMRect) => pen.getImageData(Math.ceil(box.x - sky.x), Math.ceil(box.y - sky.y), Math.floor(box.width) - 1, Math.floor(box.height) - 1).data.filter((value, i) => i % 4 === 3 && value).length;
    const over = [...document.querySelectorAll('main.workspace :is(.wrap.picks, .wrap.results, .ui-notice, h2, .lede, button)')].filter((el) => el.checkVisibility()).map((el) => el.getBoundingClientRect()).filter((box) => box.y >= sky.y && box.bottom <= sky.bottom);
    return { all: flakes(sky), covered: over.reduce((sum, box) => sum + flakes(box), 0), inside: sky.x === main.x && sky.y === main.y && sky.bottom <= main.bottom };
  });
  for (let i = 0; i < 20; i++) {
    await page.clock.runFor(1_000);
    const { all, covered, inside } = await landed();
    expect(all).toBeGreaterThan(0);
    expect(covered).toBe(0);
    expect(inside).toBe(true);
  }
  await page.evaluate(() => { document.hasFocus = () => false; dispatchEvent(new Event('blur')); });
  const still = await snowed(page);
  await page.clock.runFor(2_000);
  expect(await snowed(page)).toBe(still);
  await page.evaluate(() => { document.hasFocus = () => true; dispatchEvent(new Event('focus')); });
  await page.clock.runFor(2_000);
  expect(await snowed(page)).not.toBe(still);
});

test('no snow falls under reduced motion or with the seasonal look off', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' });
  await open(page, new Date(2026, 11, 28, 12));
  await expect(page.locator('canvas.snowfall')).toBeHidden();
  await page.emulateMedia({ reducedMotion: 'no-preference' });
  await expect(page.locator('canvas.snowfall')).toBeVisible();
  await page.locator('.nav-item', { hasText: 'Settings' }).click();
  await page.locator('.ui-setting-row', { hasText: 'Seasonal look' }).getByRole('checkbox').uncheck();
  await expect(page.locator('canvas.snowfall')).toHaveCount(0);
});
