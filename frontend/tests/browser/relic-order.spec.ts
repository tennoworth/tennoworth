import { expect, test } from '@playwright/test';

// Meso E1 sells for far more than any crack, so it heads the stack order until
// the player says to crack it anyway.
test('an overruled relic keeps its place until the next visit', async ({ page }) => {
  await page.route('**/market.json', async (route) => {
    const market = await (await route.fetch()).json();
    Object.assign((market.items.meso_e1_relic ??= {}), { low_sell: 5000, vol: 40 });
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=large');
  const nav = (name: RegExp) => page.locator('.sidebar').getByRole('button', { name }).click();
  await nav(/^Relics/);
  await page.getByRole('button', { name: 'Whole stack' }).click();
  const first = page.locator('.relic-table tbody tr').first();
  await expect(first).toContainText('Meso E1 Relic');
  await first.getByRole('button', { name: /crack Meso E1 Relic anyway/ }).click();
  await expect(first.getByRole('button', { name: /^Follow the advice for Meso E1 Relic/ })).toBeFocused();
  await nav(/^Sell/);
  await nav(/^Relics/);
  await expect(first).not.toContainText('Meso E1 Relic');
});
