import { expect, test } from '@playwright/test';
import baseMarket from '../../public/market.json' with { type: 'json' };
import { marketFile, ownInLargeSample } from './market-file';

// Meso E1 sells for far more than any crack, so it heads the stack order until
// the player says to crack it anyway.
test('an overruled relic keeps its place until the next visit', async ({ page }) => {
  await marketFile(page, (market) => ownInLargeSample(market, 'meso_e1_relic', { low_sell: 5000, vol: 40 }));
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

// At the smallest window the app allows, Why once kept 60px, a word a line,
// so two relics filled the screen. Every relic here sells intact and is slow
// to sell, the fullest decision cell there is, beside a picture.
for (const theme of ['light', 'dark'] as const) {
  test(`${theme} the relic table reads at the minimum window`, async ({ page }, info) => {
    const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==', 'base64');
    await page.emulateMedia({ colorScheme: theme });
    const relics = Object.keys(baseMarket.items).filter((slug) => slug.endsWith('_relic'));
    await marketFile(page, (market) => { for (const slug of relics) Object.assign(market.items[slug]!, { low_sell: 400, vol: 1 }); });
    await page.route('**/item-art.json', (route) => route.fulfill({ json: { items: Object.fromEntries(relics.map((slug) => [slug, 'item-art/test.png'])) } }));
    await page.route('**/item-art/*', (route) => route.fulfill({ body: png, contentType: 'image/png' }));
    await page.setViewportSize({ width: 1200, height: 800 });
    await page.goto('/?preview-desktop&sample=large');
    await page.locator('.sidebar nav').getByRole('button', { name: /^Relics/ }).click();
    const rows = page.locator('.relic-table tbody tr');
    await expect(rows.first().locator('.tag.slow')).toBeVisible();
    await expect(rows.first().locator('.item-id img')).toBeVisible();
    expect((await rows.first().locator('td.why').boundingBox())!.width).toBeGreaterThanOrEqual(160);
    const legend = (await page.locator('.key-legend').boundingBox())!.y;
    const bottoms = await rows.evaluateAll((all) => all.map((row) => row.getBoundingClientRect().bottom));
    expect(bottoms.filter((bottom) => bottom <= legend).length).toBeGreaterThanOrEqual(5);
    // The middle rungs gave way first, and the note says so.
    await expect(page.locator('.relic-table th.why')).toBeVisible();
    await expect(page.locator('.relic-table th[data-drop="1"]').first()).toBeHidden();
    await page.screenshot({ path: info.outputPath(`relics-1200-${theme}.png`) });
  });
}
