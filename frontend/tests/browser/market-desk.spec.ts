import { expect, test, type Page } from '@playwright/test';
import { readFileSync } from 'node:fs';

// The committed snapshot can predate the board, so the test publishes its own
// over real items.
const market = JSON.parse(readFileSync(new URL('../../public/market.json', import.meta.url), 'utf8'));
market.updated_at = new Date(Date.now() - 3_600_000).toISOString();
const busy = Object.keys(market.items).filter(slug => slug.endsWith('_prime_set') && market.items[slug].vol > 50).slice(0, 16);
const list = busy.slice(0, 14);
market.sell_board = {
  answers: { ...Object.fromEntries(list.map(slug => [slug, { act: 'sell_now', basis: 'price' }])), [busy[14]]: { act: 'wait', basis: 'price' } },
  sell_now: list, wait: [busy[14]],
};
async function open(page: Page) {
  await page.route(/\/market(-home)?\.json/, route => route.fulfill({ json: market }));
  await page.goto('/');
  await expect(page.locator('.desk tbody tr.item')).toHaveCount(14);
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

test('a short search ends with its last result, and a miss says so at the top', async ({ page }) => {
  await open(page);
  const search = page.getByRole('textbox', { name: 'Search items' });
  await search.fill('ash prime set');
  await expect(page.locator('.desk tbody tr.item').first()).toContainText('Ash Prime Set');
  expect(await page.locator('.list > .line').evaluateAll((lines) => lines.filter((line) => !line.textContent!.trim()).length)).toBe(0);
  await search.fill('zzzz');
  const miss = page.locator('.list > .line');
  await expect(miss).toContainText('No tradeable item matches');
  expect((await miss.boundingBox())!.y - (await page.locator('.list').boundingBox())!.y).toBeLessThan(40);
});

test('the ban answer opens with every question', async ({ page }) => {
  await open(page);
  await expect(page.locator('.faq details:visible')).toHaveCount(3);
  await page.locator('#desktop').getByRole('link', { name: /Can I get banned/ }).click();
  await expect(page.locator('#trust')).toBeInViewport();
  expect(await page.locator('.faq details:visible').count()).toBeGreaterThan(10);
});

test('on a phone the tapped row stays under the finger when the story above it closes', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  await page.locator('.desk tr.item .pick').first().click();
  const row = page.locator('.desk tr.item').nth(5);
  await row.scrollIntoViewIfNeeded();
  const before = (await row.boundingBox())!.y;
  await row.locator('td.price').click();
  await expect(row.locator('xpath=following-sibling::tr[1]')).toHaveClass(/under/);
  expect(Math.abs((await row.boundingBox())!.y - before)).toBeLessThan(2);
});

test('Baro charges are listed, and the chart is labelled under its line', async ({ page }) => {
  await open(page);
  const plot = (await page.locator('.story .plot').boundingBox())!;
  const caption = (await page.locator('.story figcaption').boundingBox())!;
  expect(caption.y).toBeGreaterThanOrEqual(plot.y + plot.height);
  expect(caption.width).toBeCloseTo(plot.width, 0);
  await expect(page.locator('.find input')).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)');
  await page.getByRole('tab', { name: 'Baro’s stock' }).click();
  const rows = await page.locator('.desk tr.item').evaluateAll(trs => trs.map(tr => [1, 2, 4].map(i => parseFloat((tr as HTMLTableRowElement).cells[i]!.textContent!.replaceAll(',', '')))));
  expect(rows.length).toBeGreaterThan(0);
  // The price shows whole platinum, so it can be half a platinum off the ratio's.
  for (const [price, ratio, ducats] of rows) expect(Math.abs(ratio! - price! / ducats! * 100)).toBeLessThanOrEqual(50 / ducats! + 0.1);
  expect(rows.map(row => row[1])).toEqual(rows.map(row => row[1]!).sort((a, b) => b - a));
});

test('a long press on the open story reports its own item', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await open(page);
  const row = page.locator('.desk tr.item').first();
  await row.locator('.pick').click();
  await page.locator('tr.under .story h3').click({ button: 'right' });
  const sheet = page.locator('dialog.site-report');
  await expect(sheet.getByRole('heading', { name: `Report · ${await row.getAttribute('data-report-name')}` })).toBeVisible();
  const link = new URL((await sheet.getByRole('link', { name: 'Post on GitHub…' }).getAttribute('href'))!);
  expect(link.searchParams.get('item')).toContain(`(${list[0]})`);
  expect(link.searchParams.get('shown')).toContain('| Price |');
});

test('a changed address opens its folded section, and All questions keeps the focus', async ({ page }) => {
  await open(page);
  await page.evaluate(() => { location.hash = '#calendar'; });
  await expect(page.locator('#calendar')).toBeInViewport();
  await page.getByRole('button', { name: 'All questions' }).press('Enter');
  await expect(page.locator('.faq summary').nth(1)).toBeFocused();
});

test('a snapshot without the board opens on Rising and gives no advice', async ({ page }) => {
  const { sell_board: _, ...older } = market;
  await page.route(/\/market(-home)?\.json/, route => route.fulfill({ json: older }));
  await page.goto('/');
  await expect(page.getByRole('tab', { name: 'Rising' })).toHaveAttribute('aria-selected', 'true');
  await expect(page.getByRole('tab', { name: 'Sell now' })).toHaveCount(0);
  await expect(page.locator('.story .answer')).toHaveCount(0);
});
