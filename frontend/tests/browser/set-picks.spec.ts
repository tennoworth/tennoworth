import { expect, test, type Page } from '@playwright/test';

// The sample owns four Ivara Prime Neuroptics and no other Ivara part. The
// price position is pinned, since each release refreshes public/market.json.
const NEUROPTICS = { avg: 12, low_sell: 12, low5_avg: 12, low20_avg: 13, top_buy: 9, median_now: 12, median_90d: 12, medians_7d: [12, 12, 12, 12, 12, 12, 12], donch_top_90d: 13, donch_bot_90d: 11, vol: 40, vol_28d: 40, buys: 4, sells: 20, ratio: 0.2 };
const DIP = { ...NEUROPTICS, median_90d: 30, donch_top_90d: 60, donch_bot_90d: 12 };

async function setPicks(page: Page, neuroptics: object, sample = 'default') {
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    Object.assign(market.items.ivara_prime_neuroptics_blueprint, neuroptics);
    delete market.calendar.primes.ivara_prime_set;
    await route.fulfill({ json: market });
  });
  await page.goto(`/?preview-desktop&sample=${sample}`);
  await page.locator('.sidebar').getByRole('button', { name: /^Set picks/ }).click();
  return page.locator('.set-table tbody tr').filter({ hasText: 'Ivara Prime' });
}

test('a spares row names its parts and opens the review with those copies', async ({ page }) => {
  const row = await setPicks(page, NEUROPTICS);
  await expect(row).toContainText('3 spare copies, 36p: Neuroptics ×3.');
  await expect(row).toContainText('1 copy stays back for the set.');
  await row.getByRole('button', { name: 'List spares: Ivara Prime' }).click();
  const review = page.getByRole('dialog', { name: 'List on warframe.market' });
  await expect(review.locator('tbody tr')).toHaveCount(1);
  await expect(review.locator('tbody tr')).toContainText('Ivara Prime Neuroptics Blueprint');
  await expect(review.locator('input[type="number"]').first()).toHaveValue('3');
  await review.getByRole('button', { name: 'Cancel' }).click();
  await expect(row.getByRole('button', { name: 'List spares: Ivara Prime' })).toBeFocused();
});

test('a part Sell waits on reads Wait here too, with the reason', async ({ page }) => {
  const row = await setPicks(page, DIP);
  await expect(row.locator('.verb')).toContainText('Wait');
  await expect(row).toContainText('Advice: wait on Neuroptics (dip near 90-day low).');
  await expect(row.getByRole('button', { name: /^List spares/ })).toHaveCount(0);
  await row.getByRole('button', { name: 'List anyway: Ivara Prime' }).click();
  await expect(page.getByRole('dialog', { name: 'List on warframe.market' }).getByRole('checkbox').first()).toBeChecked();
});

test('signed out, listing waits for the check the header offers', async ({ page }) => {
  const row = await setPicks(page, NEUROPTICS, 'logged-out');
  await expect(row.getByRole('button', { name: /^List spares/ })).toBeDisabled();
  await expect(page.locator('.view-header:visible').getByRole('button', { name: /Sign in/ })).toBeVisible();
});
