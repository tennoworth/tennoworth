import { expect, test } from '@playwright/test';

// The batch this test edits depends on how the set and its parts rank, so their
// prices are pinned: each release refreshes public/market.json, and the
// 2026-10-30 snapshot made a different, equally valid batch.
const AKBOLTO = {
  akbolto_prime_set: { avg: 65.3, buys: 5, donch_bot_90d: 64, donch_top_90d: 105, ducats: 350, low5_avg: 63.8, low_sell: 60.0, median_90d: 80.0, median_now: 65.0, medians_7d: [65.0, 65.0, 65.0, 64.0, 64.0, 65.0, 65.0], price_basis: 'unit', ratio: 0.08, sells: 61, tags: ['weapon', 'prime', 'secondary', 'set'], top_buy: 50.0, vol: 37 },
  akbolto_prime_receiver: { avg: 26.3, buys: 9, donch_bot_90d: 23, donch_top_90d: 35, ducats: 100, low5_avg: 28.8, low_sell: 28.0, median_90d: 27.0, median_now: 27.5, medians_7d: [25.0, 26.0, 25.0, 25.0, 25.0, 25.0, 27.5], price_basis: 'unit', ratio: 0.45, sells: 20, tags: ['component', 'weapon', 'prime'], top_buy: 25.0, vol: 51 },
  akbolto_prime_link: { avg: 4.2, buys: 3, donch_bot_90d: 4, donch_top_90d: 6, ducats: 45, low5_avg: 7.6, low_sell: 5.0, median_90d: 5.0, median_now: 5.0, medians_7d: [5.0, 4.0, 4.0, 5.0, 4.0, 5.0, 5.0], price_basis: 'unit', ratio: 0.23, sells: 13, tags: ['component', 'weapon', 'prime'], top_buy: 2.0, vol: 19 },
  akbolto_prime_barrel: { avg: 7.1, buys: 5, donch_bot_90d: 6, donch_top_90d: 9, ducats: 45, low5_avg: 6.8, low_sell: 5.0, median_90d: 7.0, median_now: 8.0, medians_7d: [7.0, 7.0, 7.0, 7.0, 7.0, 8.0, 8.0], price_basis: 'unit', ratio: 0.26, sells: 19, tags: ['component', 'weapon', 'prime'], top_buy: 5.0, vol: 27 },
  akbolto_prime_blueprint: { avg: 3.6, buys: 1, donch_bot_90d: 3, donch_top_90d: 5, ducats: 15, low5_avg: 4.8, low_sell: 4.0, median_90d: 4.0, median_now: 4.0, medians_7d: [3.0, 5.0, 3.0, 3.5, 4.0, 3.0, 4.0], price_basis: 'unit', ratio: 0.09, sells: 11, tags: ['weapon', 'prime', 'secondary', 'blueprint'], top_buy: 2.0, vol: 7 },
};
// Pyrana Prime asks 63p as a set against 41p for its parts (one 10p ask is
// capped at 9p, 1.5x what it sells for): a set that wins.
const PYRANA = {pyrana_prime_set: {avg: 63.3, low_sell: 63,low5_avg: 65.4,low20_avg: 111.9, top_buy: 30, price_basis: 'unit', vol: 42, ratio: 0.25, buys: 5, sells: 20, tags: ['weapon','prime','secondary','set'], ducats: 160, median_now: 64,median_90d: 80,medians_7d: [64,65,64,63,60,64,64],donch_top_90d: 85,donch_bot_90d: 60,vol_28d: 24.4}, pyrana_prime_barrel: {avg: 5.8, low_sell: 10,low5_avg: 10.4,low20_avg: 13.7, top_buy: 0, price_basis: 'unit', vol: 16, ratio: 0, buys: 0, sells: 7, tags: ['component','weapon','prime'], ducats: 15, median_now: 6,median_90d: 5,medians_7d: [6,5,5,5,5.5,5,6],donch_top_90d: 10,donch_bot_90d: 5,vol_28d: 10}, pyrana_prime_blueprint: {avg: 35.9, low_sell: 25,low5_avg: 34.4,low20_avg: 40, top_buy: 30, price_basis: 'unit', vol: 36, ratio: 0.33, buys: 2, sells: 6, tags: ['weapon','prime','secondary','blueprint'], ducats: 100, median_now: 39,median_90d: 38.5,medians_7d: [40,39,35,35,40,34.5,39],donch_top_90d: 58,donch_bot_90d: 34,vol_28d: 18.5}, pyrana_prime_receiver: {avg: 7.1, low_sell: 7,low5_avg: 8,low20_avg: 12.4, top_buy: 1, price_basis: 'unit', vol: 29, ratio: 0.07, buys: 1, sells: 15, tags: ['component','weapon','prime'], ducats: 45, median_now: 7,median_90d: 8,medians_7d: [7,7,7,7,8,8,7],donch_top_90d: 10,donch_bot_90d: 6,vol_28d: 11.9}};

// Trade Session gives the answer Sell gives: Akbolto Prime's parts sell for more
// than its set, so they go out as parts; Pyrana Prime's set wins and takes
// its parts' copies, so no Pyrana part is offered beside it.
test('Trade Session sells a set only when Sell would, and never its parts beside it', async ({ page }) => {
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items, AKBOLTO, PYRANA);
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  await page.getByRole('button', { name: /^Trade Session/ }).first().click();
  await page.getByRole('button', { name: /^Max Value/ }).click();
  await page.getByLabel('Trade budget').fill('20');
  const table = page.locator('.session-table');
  await expect(table).toContainText('Pyrana Prime Set');
  await expect(table).toContainText('Barrel, Blueprint, Receiver');
  await expect(table).toContainText('Sells better as a set: its parts would sell for 41p together.');
  await expect(table).not.toContainText('Akbolto Prime Set');
  await expect(table).not.toContainText('Pyrana Prime Barrel');
  await expect(table).toContainText('Akbolto Prime Receiver');
  await page.getByText('Target and complete sets', { exact: true }).click();
  await page.getByLabel('Include complete owned sets').uncheck();
  await expect(table).not.toContainText('Pyrana Prime Set');
});

// A set's row takes its parts' copies, so an edit cannot list more sets than
// those copies make: the review rejects the batch rather than reuse a part.
test('edited quantities cannot reuse components', async ({ page }) => {
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items, AKBOLTO, PYRANA);
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  await page.getByRole('button', { name: /^Trade Session/ }).first().click();
  await page.getByRole('button', { name: /^Max Value/ }).click();
  await page.getByLabel('Trade budget').fill('20');
  await expect(page.locator('.session-table')).toContainText('Pyrana Prime Set');
  await page.getByRole('button', { name: 'Review batch', exact: true }).click();
  const dialog = page.getByRole('dialog');
  const set = dialog.locator('tbody tr').filter({ hasText: 'Pyrana Prime Set' });
  await expect(set).toBeVisible();
  await set.locator('input[type="number"]').first().fill('2');
  await expect(dialog).toContainText('reuse components');
  await expect(dialog.getByRole('button', { name: /^Send/ })).toBeDisabled();
});

// Sell moves a winning set's copies out of its parts; Trade Session lets the
// set compete with them, so it must read the parts' copies from before that
// split. Reading Sell's scored facts left every part at 0 and the set the
// player should sell first out of the batch. This crosses the real workspace,
// its native scoring and the session planner.
test('Trade Session offers a set that wins in Sell', async ({ page }) => {
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items, AKBOLTO, PYRANA);
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  await page.getByRole('button', { name: /^Sell/ }).first().click();
  const rows = page.locator('td.col-owned').locator('xpath=ancestor::table').locator('tbody tr');
  await expect(rows.filter({ hasText: 'Pyrana Prime Set' }).locator('.set-verdict')).toHaveText(/^set$/i);
  await page.getByRole('button', { name: /^Trade Session/ }).first().click();
  // Sell's price position has the set near its 90-day low, which Plat per
  // Trade waits out; Max Value still lists it.
  await page.getByRole('button', { name: /^Plat per Trade/ }).click();
  await page.getByLabel('Trade budget').fill('20');
  await expect(page.locator('.session-batch details')).toContainText('Pyrana Prime Set: Near its 90-day low');
  await page.getByRole('button', { name: /^Max Value/ }).click();
  await expect(page.locator('.session-table')).toContainText('Pyrana Prime Set');
});

test('the Sell table offers a set that sells better than its parts, and names one that does not', async ({ page }) => {
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items, AKBOLTO, PYRANA);
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=session-sets');
  await page.getByRole('button', { name: /^Sell/ }).first().click();
  const rows = page.locator('td.col-owned').locator('xpath=ancestor::table').locator('tbody tr');
  const pyrana = rows.filter({ hasText: 'Pyrana Prime Set' });
  await expect(pyrana).toContainText('Barrel, Blueprint, Receiver');
  await expect(pyrana).toContainText('parts 41');
  await expect(pyrana.locator('.set-verdict')).toHaveText(/^set$/i);
  await expect(pyrana).toContainText('+21p');
  // Its parts are spoken for by the set row.
  await expect(rows.filter({ hasText: 'Pyrana Prime Barrel' })).toContainText(/in set/i);
  await expect(rows.filter({ hasText: 'Pyrana Prime Barrel' })).toContainText('sell 0');
  // Akbolto's parts sell for more than its set, so the set stays out of the default view.
  await expect(rows.filter({ hasText: 'Akbolto Prime Set' })).toHaveCount(0);
  await page.getByRole('button', { name: 'Sets', exact: true }).first().click();
  const akbolto = rows.filter({ hasText: 'Akbolto Prime Set' });
  await expect(akbolto).toContainText(/parts/i);
  await expect(akbolto).toContainText('sell 0');
});
