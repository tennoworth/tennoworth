import { expect, test, type Page } from '@playwright/test';
import { marketFile } from './market-file';
import { rememberOrders } from './remembered-orders';

const line = (page: Page) => page.locator('.view-pane:not([hidden])').getByRole('group', { name: 'Hidden listings' });
const open = (page: Page, view: RegExp) => page.locator('.sidebar').getByRole('button', { name: view }).click();
const cellOf = (page: Page, label: string) => page.locator('.view-pane:not([hidden]) .ui-totals > *', { hasText: label });
const website = (page: Page, change: string, ...args: unknown[]) => page.evaluate(([name, rest]) => (window as any).website[name](...rest), [change, args] as const);
const reread = (page: Page) => page.evaluate(() => (window as any).nativeEvent('inventory-changed'));

/** Sends the Primed Flow pick: every free copy, unless `quantity` says fewer. */
async function send(page: Page, quantity?: number) {
  await page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' }).click();
  const review = page.getByRole('dialog');
  if (quantity) await review.getByRole('spinbutton', { name: /^Quantity/ }).fill(String(quantity));
  await review.getByRole('button', { name: /^Send \d+ listings?$/ }).click();
  await expect(review.locator('p.lead').first()).toContainText('created');
  await review.getByRole('button', { name: 'Done' }).click();
  await expect(review).toHaveCount(0);
}

test('listing every free copy leaves a way in Sell to show it to buyers', async ({ page }, testInfo) => {
  await marketFile(page, (market) => { Object.assign(market.items.primed_flow!, { avg: 29.7, low_sell: 30, low5_avg: 34.4 }); });
  await rememberOrders(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await expect(line(page)).toHaveCount(0);
  const before = await page.evaluate(() => (window as any).asked.fetch_orders);
  await send(page);
  // No copy is free, so the pick and its receipt are gone.
  await expect(page.locator('.rs.receipt')).toHaveCount(0);
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toHaveCount(0);
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await expect(line(page)).toContainText('Primed Flow ×6 at 30p');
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
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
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
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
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
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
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
  await expect(line(page).getByRole('button', { name: 'Make visible' })).toHaveCount(0);
  // Never beside Keep hidden alone: the way to sell is the first button.
  await expect(line(page).locator('.btn')).toHaveText([/My orders/, 'Keep hidden']);
  await line(page).getByRole('button', { name: /My orders/ }).click();
  await expect(page.locator('.orders-table tbody tr')).toHaveCount(4);
});

const wrong = (kind: string, certain = true) => ({ kind, listed: 1, fits: 0, scanned: 0, given: 0, unsure: 0, certain });
const setVerdicts = (page: Page, verdicts: unknown) => page.evaluate((v) => { (window as any).asked.verdicts = v; }, verdicts);
const shown = (page: Page) => page.evaluate(() => (window as any).asked.shown);

test('a listing the scan proves wrong is left to My orders, also when that is learned at the press', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await website(page, 'add', 'sold_one', 1, { name: 'Sold One', visible: false });
  await website(page, 'add', 'good_one', 1, { name: 'Good One', visible: false });
  await setVerdicts(page, { 'web-sold_one': wrong('not_owned') });
  await reread(page);
  await expect(line(page)).toContainText('1 listing is hidden from buyers');
  await expect(line(page)).toContainText('Good One ×1 at 26p');
  await expect(line(page)).not.toContainText('Sold One');

  await setVerdicts(page, { 'web-sold_one': wrong('not_owned'), 'web-good_one': wrong('kept') });
  await line(page).getByRole('button', { name: 'Make visible' }).click();
  await expect(line(page)).toHaveCount(0);
  expect(await shown(page)).toEqual([]);
});

test('a press shows nothing whose price is not the one on the line', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await website(page, 'add', 'one', 1, { name: 'One', rank: 5, visible: false });
  await website(page, 'add', 'two', 1, { name: 'Two', visible: false });
  await reread(page);
  await expect(line(page)).toContainText('One · rank 5 ×1 at 26p and Two ×1 at 26p');
  await website(page, 'edit', 'two', { platinum: 5 });
  await line(page).getByRole('button', { name: 'Make visible' }).click();
  await expect(line(page)).toContainText('Two ×1 at 5p');
  await expect(line(page).getByRole('alert')).toContainText('the listing changed');
  await expect(line(page)).not.toContainText('One');
  expect(await shown(page)).toEqual(['web-one']);
});

test('nothing is offered before the listings are checked against the scan', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await setVerdicts(page, 'pending');
  await website(page, 'add', 'one', 1, { name: 'One', visible: false });
  await reread(page);
  await expect(cellOf(page, 'Listed')).toContainText('2');
  await expect(line(page)).toHaveCount(0);
  // A check that failed leaves the listing to My orders, where each is seen.
  await setVerdicts(page, 'failed');
  await reread(page);
  await expect(line(page)).toContainText('One');
  await expect(line(page).getByRole('button', { name: 'Make visible' })).toHaveCount(0);
  await expect(line(page).getByRole('button', { name: /My orders/ })).toBeVisible();
});

test('a hide the market did not answer is still the player\'s own', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await open(page, /^My orders/);
  await page.evaluate(() => { (window as any).asked.timeout = true; });
  await page.getByRole('button', { name: 'ON: Pyrana Prime Set is visible to buyers' }).click();
  await expect(page.getByRole('button', { name: /^OFF: Pyrana Prime Set/ })).toBeVisible();
  await open(page, /^Sell/);
  await expect(line(page)).toHaveCount(0);
});

test('a receipt on screen says it already; the line speaks once it does not', async ({ page }) => {
  await marketFile(page, (market) => { Object.assign(market.items.primed_flow!, { avg: 29.7, low_sell: 30, low5_avg: 34.4 }); });
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await send(page, 2);
  await expect(page.locator('.rs.receipt')).toContainText('hidden');
  await expect(cellOf(page, 'Listed')).toContainText('2');
  await expect(line(page)).toHaveCount(0);
  const panel = page.getByRole('region', { name: 'Top picks', exact: true });
  await panel.locator('.rail-toggle').click();
  await expect(line(page)).toContainText('Primed Flow ×2 at 30p');
  await panel.locator('.rail-toggle').click();
  await expect(line(page)).toHaveCount(0);
  await website(page, 'add', 'other', 1, { name: 'Other', visible: false });
  await reread(page);
  await expect(line(page)).toContainText('2 listings are hidden from buyers');
});

test('losing the scan\'s word takes Make visible away, and a failed press reads the orders once', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await website(page, 'add', 'one', 1, { name: 'One', visible: false });
  await reread(page);
  const press = line(page).getByRole('button', { name: 'Make visible' });
  await expect(press).toBeVisible();
  await page.evaluate(() => { (window as any).asked.failing = true; });
  const before = await page.evaluate(() => (window as any).asked.protection_state);
  await press.click();
  await expect(line(page).getByRole('alert')).toContainText('could not be checked');
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => (window as any).asked.protection_state)).toBe(before + 1);
  await page.evaluate(() => { (window as any).asked.failing = false; (window as any).asked.gap = 'inventory_changed'; });
  await reread(page);
  await expect(press).toHaveCount(0);
  await expect(line(page).getByRole('button', { name: /My orders/ })).toBeVisible();
  expect(await shown(page)).toEqual([]);
});

test('a resumed batch that adds copies brings a kept listing back', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=batch-pending');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await website(page, 'remove', 'primed_flow');
  await website(page, 'add', 'primed_flow', 1, { visible: false });
  await reread(page);
  await line(page).getByRole('button', { name: 'Keep hidden' }).click();
  await expect(line(page)).toHaveCount(0);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(line(page)).toContainText('Primed Flow ×2');
});

/** Gaming Mode's Orders as Sell opens it on four hidden listings, beside one
 *  visible listing that is priced too high. */
async function openGamingHidden(page: Page, before = async () => {}) {
  await rememberOrders(page);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeFocused();
  await before();
  await page.evaluate(() => { (window as any).asked.asks = { pyrana_prime_set: 10 }; });
  for (const name of ['Arcane A', 'Arcane B', 'Arcane C', 'Arcane D']) await website(page, 'add', name.toLowerCase().replace(' ', '_'), 1, { name, visible: false });
  await reread(page);
  const notice = page.getByRole('group', { name: 'Hidden listings' });
  await expect(notice).toContainText('4 listings are hidden from buyers');
  await expect(notice.getByRole('button', { name: 'Make visible' })).toHaveCount(0);
  await notice.getByRole('button', { name: /Orders/ }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('tab', { name: 'Orders' })).toHaveAttribute('aria-selected', 'true');
  const rows = page.locator('.gm-pane:not([hidden]) .gm-row');
  await expect(rows).toHaveCount(4);
  await expect(rows.first()).toBeFocused();
  return rows;
}

for (const theme of ['light', 'dark'] as const) test(`${theme} Gaming Mode shows hidden listings one by one and never leaves another control under the cursor`, async ({ page }, testInfo) => {
  await page.emulateMedia({ colorScheme: theme });
  const rows = await openGamingHidden(page);
  const head = page.locator('.gm-pane:not([hidden]) .gm-head');
  await expect(head).toContainText('1 needs a fix');
  await expect(head).toContainText('fix · Show all to fix all prices');
  await page.keyboard.press('x');
  await page.screenshot({ path: testInfo.outputPath(`gaming-orders-hidden-${theme}.png`) });
  for (let left = 3; left >= 0; left--) {
    await expect(page.locator('.gm-pane:not([hidden]) .gm-row:focus')).toContainText('Show');
    await page.keyboard.press('Enter');
    await expect(rows).toHaveCount(left);
  }
  expect((await shown(page)).length).toBe(4);
  const all = page.getByRole('button', { name: 'Show all' });
  await expect(all).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath(`gaming-orders-none-hidden-${theme}.png`) });
  await page.keyboard.press('Enter');
  await expect(rows).toHaveCount(5);
  await expect(rows.first()).toBeFocused();
  await page.screenshot({ path: testInfo.outputPath(`gaming-orders-all-${theme}.png`) });
  expect(await page.evaluate(() => (window as any).asked.hidden)).toEqual([]);
});

test('Gaming Mode\'s hidden view holds what the line counted; the rest stay under Show all', async ({ page }, testInfo) => {
  const verdicts = { 'web-sold_one': wrong('not_owned'), 'web-arcane_c': wrong('rank_short', false) };
  const rows = await openGamingHidden(page, async () => {
    const notice = page.getByRole('group', { name: 'Hidden listings' });
    await website(page, 'add', 'kept_one', 1, { name: 'Kept One', visible: false });
    await reread(page);
    await notice.getByRole('button', { name: 'Keep hidden' }).click();
    await expect(notice).toHaveCount(0);
    await website(page, 'add', 'sold_one', 1, { name: 'Sold One', visible: false });
    await setVerdicts(page, verdicts);
  });
  await expect(rows.filter({ hasText: /Kept One|Sold One/ })).toHaveCount(0);
  await expect(rows.filter({ hasText: 'Arcane C' })).toContainText('check the listing yourself');
  const focused = page.locator('.gm-pane:not([hidden]) .gm-row:focus');
  const all = page.getByRole('button', { name: 'Show all' });

  // Its copies changed and are being checked again: the row stays in hand.
  await setVerdicts(page, 'pending');
  await website(page, 'edit', 'arcane_a', { quantity: 3 });
  await reread(page);
  await expect(focused).toContainText('26p · 3 listed');
  await expect(rows).toHaveCount(4);
  // The scan now rules it out: the row goes, and not to a neighbour's Show.
  await setVerdicts(page, { ...verdicts, 'web-arcane_a': wrong('not_owned') });
  await reread(page);
  await expect(rows).toHaveCount(3);
  await expect(all).toBeFocused();
  // Taken down elsewhere.
  await rows.first().focus();
  await website(page, 'remove', 'arcane_b');
  await reread(page);
  await expect(rows).toHaveCount(2);
  await expect(all).toBeFocused();
  expect(await shown(page)).toEqual([]);

  for (const left of [1, 0]) { await rows.first().click(); await expect(rows).toHaveCount(left); }
  await expect(page.locator('.gm-pane:not([hidden]) .gm-empty')).toContainText('kept hidden');
  await expect(page.locator('.gm-pane:not([hidden]) .gm-head')).not.toContainText('hidden from buyers');
  await page.screenshot({ path: testInfo.outputPath('gaming-orders-others-left.png') });
  await all.click();
  await expect(rows.filter({ hasText: 'Kept One' })).toContainText('Show');
  await expect(rows.filter({ hasText: 'Sold One' })).toContainText('Delete');
});

test('Gaming Mode forgets the hidden view on leaving Orders', async ({ page }) => {
  const rows = await openGamingHidden(page);
  await page.getByRole('tab', { name: 'Watches' }).click();
  await page.getByRole('tab', { name: 'Orders' }).click();
  await expect(rows.filter({ hasText: 'Pyrana Prime Set' })).toHaveCount(1);
  await expect(page.getByRole('button', { name: 'Show all' })).toHaveCount(0);
});

for (const theme of ['light', 'dark'] as const) test(`${theme} Gaming Mode names the hidden listings and shows them with A`, async ({ page }, testInfo) => {
  await rememberOrders(page);
  await page.emulateMedia({ colorScheme: theme });
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' });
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
  await expect(pick).toBeFocused();
  // Not List all picks beside the line, once the pad's own recovery has run.
  await page.waitForTimeout(200);
  await expect(pick).toBeFocused();
  await website(page, 'add', 'primed_continuity', 1, { name: 'Primed Continuity', visible: false });
  await reread(page);
  await expect(notice).toBeVisible();
  await notice.getByRole('button', { name: 'Keep hidden' }).focus();
  await page.keyboard.press('Enter');
  await expect(notice).toHaveCount(0);
  await expect(pick).toBeFocused();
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
