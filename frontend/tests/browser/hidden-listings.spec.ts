import { expect, test, type Page } from '@playwright/test';
import { rememberOrders } from './remembered-orders';

const line = (page: Page) => page.locator('.view-pane:not([hidden])').getByRole('group', { name: 'Hidden listings' });
const open = (page: Page, view: RegExp) => page.locator('.sidebar').getByRole('button', { name: view }).click();
const website = (page: Page, change: string, ...args: unknown[]) => page.evaluate(([name, rest]) => (window as any).website[name](...rest), [change, args] as const);
const reread = (page: Page) => page.evaluate(() => (window as any).nativeEvent('inventory-changed'));

/** Sends the Primed Flow pick: every free copy, unless `quantity` says fewer. */
async function send(page: Page, quantity?: number) {
  await page.getByRole('button', { name: 'List Primed Flow on WFM' }).click();
  const review = page.getByRole('dialog');
  if (quantity) await review.getByRole('spinbutton', { name: /^Quantity/ }).fill(String(quantity));
  await review.getByRole('button', { name: /^Send \d+ listings?$/ }).click();
  await expect(review.locator('p.lead').first()).toContainText('created');
  await review.getByRole('button', { name: 'Done' }).click();
  await expect(review).toHaveCount(0);
}

test('listing every free copy leaves a way in Sell to show it to buyers', async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  await expect(line(page)).toHaveCount(0);
  const before = await page.evaluate(() => (window as any).asked.fetch_orders);
  await send(page);
  // No copy is free, so the pick and its receipt are gone.
  await expect(page.locator('.rs.receipt')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toHaveCount(0);
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await expect(line(page)).toContainText('Primed Flow');
  await page.screenshot({ path: testInfo.outputPath('hidden-line.png') });

  await line(page).getByRole('button', { name: 'Make visible' }).click();
  await expect(line(page)).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => document.activeElement !== document.body)).toBe(true);
  expect(await page.evaluate(() => (window as any).asked.fetch_orders)).toBe(before);
  await open(page, /^My orders/);
  await expect(page.getByRole('button', { name: /^ON: Primed Flow/ })).toBeVisible();
});

test('a listing the player hides, or keeps hidden, is not brought up again', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  await open(page, /^My orders/);
  await page.getByRole('button', { name: 'ON: Pyrana Prime Set is visible to buyers' }).click();
  await expect(page.getByRole('button', { name: /^OFF: Pyrana Prime Set/ })).toBeVisible();
  await open(page, /^Sell/);
  await expect(line(page)).toHaveCount(0);

  await send(page);
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await line(page).getByRole('button', { name: 'Keep hidden' }).click();
  await expect(line(page)).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => document.activeElement !== document.body)).toBe(true);
  await reread(page);
  await open(page, /^My orders/);
  await expect(page.getByRole('button', { name: /^OFF: Primed Flow/ })).toBeVisible();
  await open(page, /^Sell/);
  await expect(line(page)).toHaveCount(0);

  // One hidden since is news, and the only one the line would show.
  await website(page, 'add', 'arcane_energize', 1, { name: 'Arcane Energize', visible: false });
  await reread(page);
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await expect(line(page)).toContainText('Arcane Energize');
  await expect(line(page)).not.toContainText('Primed Flow');
});

test('a listing that could not be shown stays on the line with the reason', async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  await website(page, 'add', 'arcane_energize', 1, { name: 'Arcane Energize', visible: false });
  await website(page, 'add', 'primed_flow', 1, { visible: false });
  await reread(page);
  await expect(line(page)).toContainText('2 listings are hidden from buyers');
  await page.evaluate(() => { (window as any).asked.refuse = ['primed_flow']; });
  await line(page).getByRole('button', { name: 'Make visible' }).click();
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await expect(line(page).getByRole('alert')).toContainText('too many requests');
  await expect(line(page)).not.toContainText('Arcane Energize');
  await page.screenshot({ path: testInfo.outputPath('hidden-failed.png') });
  // Taken down elsewhere meanwhile: there is nothing left to show.
  await website(page, 'remove', 'primed_flow');
  await line(page).getByRole('button', { name: 'Make visible' }).click();
  await expect(line(page)).toHaveCount(0);
});

test('the line says nothing while the listings are not known', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=locked');
  await expect(page.locator('.statusbar').getByRole('button', { name: 'Unlock' })).toBeVisible();
  await expect(line(page)).toHaveCount(0);
  await page.locator('.statusbar').getByRole('button', { name: 'Unlock' }).click();
  await expect(page.locator('.statusbar')).toContainText('live');
  await website(page, 'edit', 'pyrana_prime_set', { visible: false });
  await reread(page);
  await expect(line(page)).toContainText('Pyrana Prime Set');
});

test('My orders opens on the hidden listings when the line cannot name them all', async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow on WFM' })).toBeVisible();
  for (const name of ['Arcane A', 'Arcane B', 'Arcane C', 'Arcane D']) await website(page, 'add', name.toLowerCase().replace(' ', '_'), 1, { name, visible: false });
  await reread(page);
  await expect(line(page)).toContainText('4 listings are hidden from buyers');
  await expect(line(page)).toContainText('2 more');
  for (const theme of ['light', 'dark'] as const) for (const [width, height] of [[320, 700], [1200, 480], [1440, 900]]) {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width, height });
    const button = line(page).getByRole('button', { name: 'Keep hidden' });
    await button.scrollIntoViewIfNeeded();
    await expect(button).toBeInViewport({ ratio: 1 });
    expect(await line(page).evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
    await page.screenshot({ path: testInfo.outputPath(`hidden-${theme}-${width}.png`) });
  }
  await line(page).getByRole('button', { name: /My orders/ }).click();
  await expect(page.locator('.orders-table tbody tr')).toHaveCount(4);
});

for (const theme of ['light', 'dark'] as const) test(`${theme} Gaming Mode names the hidden listings and shows them with A`, async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.emulateMedia({ colorScheme: theme });
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow on WFM' });
  await expect(pick).toBeFocused();
  await website(page, 'add', 'arcane_energize', 1, { name: 'Arcane Energize', visible: false });
  await reread(page);
  const notice = page.getByRole('group', { name: 'Hidden listings' });
  await expect(notice).toContainText('1 listing is hidden from buyers');
  await expect(pick).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath(`gaming-hidden-${theme}.png`) });
  await page.keyboard.press('ArrowUp');
  await expect(notice.getByRole('button', { name: 'Make visible' })).toBeFocused();
  await page.keyboard.press('Enter');
  await expect(notice).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => document.activeElement?.closest('.gm-pane') != null)).toBe(true);
});

for (const lang of ['en', 'de', 'pseudo']) test(`a listed pick shows its state and its action whole in ${lang}`, async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.goto(`/?preview-desktop&sample&lang=${lang}`);
  const pick = page.locator('.picks-table tr.pick', { hasText: 'Primed Flow' });
  await pick.locator('.pick-list').click();
  const review = page.getByRole('dialog');
  await review.locator('input[type="number"]:not(.price)').first().fill('2');
  await review.locator('button.primary').click();
  await expect(review.locator('.outcome')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.locator('.rs.receipt')).toBeVisible();
  for (const width of [1200, 1280, 1360, 1440]) {
    await page.setViewportSize({ width, height: 900 });
    await page.screenshot({ path: testInfo.outputPath(`receipt-${lang}-${width}.png`) });
    for (const part of ['.tag:not(td.col-name .tag)', '.pick-list']) {
      const cut = await pick.locator(part).first().evaluate((el) => {
        const box = el.getBoundingClientRect();
        const cell = el.closest('td')!.getBoundingClientRect();
        const pane = el.closest('.scroll')!.getBoundingClientRect();
        return Math.max(el.scrollWidth - el.clientWidth, box.right - Math.min(cell.right, pane.right), cell.left - box.left, box.bottom - cell.bottom);
      });
      expect(cut, `${part} at ${width}`).toBeLessThanOrEqual(0.5);
    }
  }
  // Its button goes with the press; focus stays in the row.
  await pick.locator('.pick-list').focus();
  await page.keyboard.press('Enter');
  await expect(pick.locator('.pick-list')).toHaveCount(0);
  await expect(pick.locator('.rs.receipt [data-pick]')).toBeFocused();
});
