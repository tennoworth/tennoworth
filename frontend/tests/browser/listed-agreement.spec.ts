import { expect, test, type Page } from '@playwright/test';
import { rememberOrders } from './remembered-orders';

const cell = (page: Page, label: string) => page.locator('.view-pane:not([hidden]) .ui-totals > *', { hasText: label });
const open = (page: Page, view: RegExp) => page.locator('.sidebar').getByRole('button', { name: view }).click();

test('Sell counts the listings before My orders is opened', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=orders-unowned');
  await expect(cell(page, 'Needs fixing')).toContainText('1');
  await expect(page.locator('.sidebar').getByRole('button', { name: /^My orders/ }).locator('.badge')).toHaveText('1');
  await open(page, /^My orders/);
  await expect(page.getByRole('region', { name: 'My WFM listings' }).getByText('1 not owned')).toBeVisible();
  await expect(cell(page, 'Needs fixing')).toContainText('1');
});

/** Lists the Primed Flow pick and closes the review; its row says so. */
async function listPick(page: Page, before?: () => Promise<unknown>) {
  await page.goto('/?preview-desktop&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' });
  await expect(pick).toBeVisible();
  await before?.();
  await pick.click();
  const review = page.getByRole('dialog');
  // Copies stay free: a pick with none left leaves Top picks, receipt and all.
  await review.getByRole('spinbutton', { name: /^Quantity/ }).fill('2');
  const send = review.getByRole('button', { name: /^Send \d+ listings?$/ });
  await expect(send).toBeEnabled();
  const { protection_state } = await readsOf(page);
  await send.click();
  await expect(review.locator('p.lead').first()).toContainText(/created|updated/);
  // The send is read back at once, with the review still open.
  await expect.poll(async () => (await readsOf(page)).protection_state).toBeGreaterThan(protection_state);
  await page.keyboard.press('Escape');
  const receipt = page.locator('.rs.receipt');
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  return { pick, receipt };
}
const soldElsewhere = { id: 1, trade: { partner: 'x', kind: 'sale', plat: 30, items: [], log_stamp: null }, adjusted: [], closed: [] };
const native = (page: Page, name: string, payload?: unknown) => page.evaluate(([event, value]) => (window as any).nativeEvent(event, value), [name, payload] as const);
const readsOf = (page: Page) => page.evaluate(() => ({ ...(window as any).asked }));

// Sell is where the player acts on a listing, so it learns of a change made
// anywhere else by itself.
test('Sell follows a listing changed or taken down outside the app, without My orders', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  const before = (await readsOf(page)).fetch_orders;
  const shown = page.getByRole('button', { name: 'Make Primed Flow · rank 0 visible to buyers' });
  await expect(shown).toBeVisible();

  await page.evaluate(() => (window as any).website.edit('primed_flow', { platinum: 81, visible: true, per_trade: null }));
  await native(page, 'inventory-changed');
  await expect(receipt).toContainText('81p');
  await expect(shown).toHaveCount(0);

  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await native(page, 'trade-detected', soldElsewhere);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
  // The holdings read carried the orders: no request of their own.
  expect((await readsOf(page)).fetch_orders).toBe(before);
});

test('Sell reads the orders back after a sale even when the first read fails', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  await page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.failing = true; });
  await native(page, 'trade-detected', soldElsewhere);
  await page.clock.runFor(1_000);
  await expect(receipt).toBeVisible();
  await page.evaluate(() => { (window as any).asked.failing = false; });
  await page.clock.runFor(3 * 60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing the market does not show yet stays listed for a minute, not longer', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page, () => page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.unseen = true; }));
  await page.clock.runFor(20_000);
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  await page.clock.runFor(60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing edited or deleted in My orders changes its receipt in Sell', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);

  await open(page, /^My orders/);
  const row = page.locator('.orders-table tr', { hasText: 'Primed Flow' });
  await row.locator('button.edit').click();
  await row.locator('.price-input').fill('77');
  await page.keyboard.press('Enter');
  await expect(row.locator('.price-input')).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toContainText('77p');

  await open(page, /^My orders/);
  await row.getByRole('button', { name: /^Delete/ }).click();
  await row.getByRole('button', { name: 'Confirm' }).click();
  await expect(row).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

/** What Own says is listed of Primed Flow, wherever Sell shows the row. */
const ownListed = (page: Page) => page.locator('.view-pane:not([hidden]) tr', { hasText: 'Primed Flow' }).locator('.quantity-note.listed');

test('Sell counts what a resumed batch listed, without My orders', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=batch-pending');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await native(page, 'inventory-changed');
  await expect(ownListed(page)).toHaveCount(0);
  const before = await readsOf(page);
  await page.getByRole('button', { name: 'Resume' }).click();
  await expect(ownListed(page).first()).toHaveText(/^\D*2\D*$/);
  const after = await readsOf(page);
  expect([after.fetch_orders - before.fetch_orders, after.protection_state - before.protection_state]).toEqual([0, 1]);
});

test('signing out takes the account\'s listings off Sell', async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample');
  await expect(page.getByRole('button', { name: 'List Primed Flow · rank 0 on WFM' })).toBeVisible();
  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await page.evaluate(() => (window as any).website.add('primed_flow', 1));
  await native(page, 'inventory-changed');
  await expect(ownListed(page).first()).toHaveText(/^\D*1\D*$/);
  await open(page, /^Settings/);
  const before = await readsOf(page);
  await page.getByRole('button', { name: 'Sign out', exact: true }).click();
  await page.getByRole('button', { name: 'Sign out now', exact: true }).click();
  // Signed out, Sell shows estimates and is called Opportunities.
  await open(page, /^Opportunities/);
  await expect(page.locator('.view-pane:not([hidden]) tr', { hasText: 'Primed Flow' }).last()).toBeVisible();
  await expect(ownListed(page)).toHaveCount(0);
  const after = await readsOf(page);
  expect([after.fetch_orders - before.fetch_orders, after.protection_state - before.protection_state]).toEqual([0, 1]);
});

for (const view of ['Sell', 'My orders']) test(`unlocking with ${view} open reads the orders once`, async ({ page }) => {
  await rememberOrders(page);
  await page.goto('/?preview-desktop&sample=locked');
  const strip = page.locator('.statusbar');
  await expect(strip.getByRole('button', { name: 'Unlock' })).toBeVisible();
  // My orders asks for the saved sign-in by itself.
  if (view === 'My orders') await open(page, /^My orders/);
  else await strip.getByRole('button', { name: 'Unlock' }).click();
  await expect(strip).toContainText('live');
  await page.waitForTimeout(500);
  expect(await readsOf(page)).toMatchObject({ answered: { fetch_orders: 0, protection_state: 1 } });
});
