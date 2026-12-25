import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';

// The committed snapshot can predate the board, so the test publishes its own
// over real items.
const market = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8'));
const busy = Object.keys(market.items).filter(slug => slug.endsWith('_prime_set') && market.items[slug].vol > 50).slice(0, 14);
const list = busy.slice(0, 12);
market.sell_board = {
  answers: { ...Object.fromEntries(list.map(slug => [slug, { act: 'sell_now', basis: 'price' }])), [busy[12]]: { act: 'wait', basis: 'price' } },
  sell_now: list, wait: [busy[12]],
};
async function open(page: Page) {
  await page.route(/\/market(-home)?\.json/, route => route.fulfill({ json: market }));
  await page.goto('/');
  await expect(page.locator('.desk tbody tr.item')).toHaveCount(12);
}
const fits = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth);

for (const mode of ['light', 'dark'] as const) for (const [width, height] of [[320, 480], [390, 844], [820, 1180], [1440, 900]]) {
  test(`${mode} a row opens its price story at ${width}px`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: mode });
    await page.setViewportSize({ width, height });
    await open(page);
    const row = page.locator('.desk tr.item').nth(2);
    const name = (await row.getAttribute('data-report-name'))!;
    await row.locator('td.price').click();
    const story = page.locator('.story');
    await expect(story).toHaveCount(1);
    await expect(story.getByRole('heading')).toContainText(name);
    await expect(story).toContainText('Sell now.');
    if (width < 768) expect(await row.evaluate(tr => tr.nextElementSibling?.querySelector('.story') != null)).toBe(true);
    else expect((await story.boundingBox())!.x).toBeGreaterThan((await row.boundingBox())!.x + 100);
    expect(await fits(page)).toBe(true);
    await page.screenshot({ path: info.outputPath(`desk-${mode}-${width}.png`) });
  });
}

test('resizing across the phone width moves the story without losing it', async ({ page }) => {
  await open(page);
  await page.locator('.desk tr.item .pick').nth(3).click();
  const heading = page.locator('.story h3');
  const name = await heading.textContent();
  await page.setViewportSize({ width: 390, height: 800 });
  await expect(page.locator('tr.under .story h3')).toHaveText(name!);
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.locator('.side .story h3')).toHaveText(name!);
});

test('Enter in the search reaches the first result with its story open', async ({ page }) => {
  await open(page);
  await page.getByRole('textbox', { name: 'Search items' }).fill('ash prime set');
  await page.keyboard.press('Enter');
  await expect(page.locator('.desk .pick').first()).toBeFocused();
  await expect(page.locator('.side .story h3')).toContainText('Ash Prime Set');
});

test('the ban answer opens with every question', async ({ page }) => {
  await open(page);
  await expect(page.locator('.faq details:visible')).toHaveCount(3);
  await page.locator('#desktop').getByRole('link', { name: /Can I get banned/ }).click();
  await expect(page.locator('#trust')).toBeInViewport();
  expect(await page.locator('.faq details:visible').count()).toBeGreaterThan(10);
});

test('a snapshot without the board opens on Rising and gives no advice', async ({ page }) => {
  const { sell_board: _, ...older } = market;
  await page.route(/\/market(-home)?\.json/, route => route.fulfill({ json: older }));
  await page.goto('/');
  await expect(page.getByRole('tab', { name: 'Rising' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab', { name: 'Sell now' })).toHaveCount(0);
  await expect(page.locator('.story .answer')).toHaveCount(0);
});
