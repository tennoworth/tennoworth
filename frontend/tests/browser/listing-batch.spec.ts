import { expect, test } from '@playwright/test';
import { marketFile } from './market-file';
import { pinSessionSetsMarket } from './sample-market';

/**
 * An interrupted listing batch holds up to two kinds of unfinished work, and
 * they are not interchangeable. An item that was never sent can be resumed; an
 * item whose send outcome the market never confirmed may already be live, so
 * Resume checks current orders before sending anything for it, and My Orders
 * stays one click away for whatever that check cannot settle.
 *
 * This drives the real styled shell, because the banner is what tells the user
 * either of these exists - and a batch that renders nothing is a batch they
 * cannot see or clear.
 */

const PENDING = /Interrupted batch from/;

test('a never-sent item offers Resume', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=batch-pending');
  await expect(page.locator('.shell')).toBeVisible();

  const banner = page.locator('section', { hasText: PENDING }).last();
  await expect(banner).toBeVisible();
  await expect(banner).toContainText('1 pending');
  await expect(banner.getByRole('button', { name: 'Resume' })).toBeVisible();
  await expect(banner.getByRole('button', { name: 'Discard' })).toBeVisible();
  // It names what it is waiting to send.
  await expect(banner).toContainText('Waiting: Primed Flow');
});

test('Discard asks first, and Escape keeps the batch', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=batch-pending');
  const banner = page.locator('section', { hasText: PENDING }).last();
  await banner.getByRole('button', { name: 'Discard' }).click();
  const ask = banner.getByRole('group');
  await expect(ask).toContainText('Discard this batch?');
  await expect(ask.getByRole('button', { name: 'Keep it' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(ask).toHaveCount(0);
  await expect(banner).toContainText('1 pending');
  await banner.getByRole('button', { name: 'Discard' }).click();
  await banner.getByRole('button', { name: 'Discard batch' }).click();
  await expect(page.locator('section', { hasText: PENDING })).toHaveCount(0);
  // The buttons went with the banner; focus returns to the view.
  await expect(page.locator('body')).not.toBeFocused();
  await expect.poll(() => page.evaluate(() => document.activeElement?.closest('main') != null)).toBe(true);
});

// Nothing new is sent while a batch is saved, so Trade Session shows the
// banner too, says why Review batch is off, and leaves the waiting item out.
test('Trade Session shows the interrupted batch and plans around it', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=batch-pending');
  await page.getByRole('button', { name: /^Trade Session/ }).first().click();
  const pane = page.locator('.view-pane:not([hidden])');
  await expect(pane.locator('section', { hasText: PENDING })).toContainText('Waiting: Primed Flow');
  await expect(pane.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
  await expect(pane).toContainText('Resume or discard the interrupted batch above first.');
  await expect(pane.locator('.session-batch details')).toContainText('Primed Flow: Waiting in an interrupted batch');
  // Sell shows the same banner, hidden: focus stays in this one.
  const banner = pane.locator('section', { hasText: PENDING });
  await banner.getByRole('button', { name: 'Discard' }).click();
  await expect(banner.getByRole('group').getByRole('button', { name: 'Keep it' })).toBeFocused();
  await page.keyboard.press('Escape');
  await expect(banner.getByRole('group')).toHaveCount(0);
  await expect(banner.getByRole('button', { name: 'Discard' })).toBeFocused();
});

test('an unconfirmed outcome says so and offers Resume beside My Orders', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=batch-uncertain');
  await expect(page.locator('.shell')).toBeVisible();

  const banner = page.locator('section', { hasText: PENDING }).last();
  await expect(banner).toBeVisible();
  await expect(banner).toContainText('1 with an unknown outcome');
  // The consequence and the next step, not just a label.
  await expect(banner).toContainText('may already be live');
  await expect(banner).toContainText('Resume checks your current orders first');
  await expect(banner.getByRole('button', { name: 'Review in My Orders' })).toBeVisible();
  await expect(banner.getByRole('button', { name: 'Discard' })).toBeVisible();
  await expect(banner.getByRole('button', { name: 'Resume' })).toBeVisible();
});

test('the banner stays readable at every required size in both themes', async ({ page }, testInfo) => {
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=batch-uncertain');
    await expect(page.locator('.shell')).toBeVisible();
    const banner = page.locator('section', { hasText: PENDING }).last();
    await expect(banner).toBeVisible();

    for (const [width, height] of [[1200, 700], [320, 700], [1200, 480], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      expect(
        await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1),
        `no horizontal overflow at ${width}x${height}`,
      ).toBe(true);
      await banner.scrollIntoViewIfNeeded();
      await expect(banner, `visible at ${width}x${height}`).toBeVisible();
      const box = await banner.boundingBox();
      expect(box, `laid out at ${width}x${height}`).not.toBeNull();
      await page.screenshot({ path: testInfo.outputPath(`batch-uncertain-${theme}-${width}x${height}.png`) });
    }
  }
});

test('a completed journal left on disk stays visible and removable', async ({ page }) => {
  for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=batch-finished');
    const banner = page.locator('section', { hasText: 'Completed batch still saved.' }).last();
    await expect(banner).toBeVisible();
    await expect(banner.getByRole('button', { name: 'Discard record' })).toBeVisible();
    for (const [width, height] of [[1200, 700], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      await banner.scrollIntoViewIfNeeded();
      await expect(banner).toBeVisible();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
    }
  }
});

test('a finished batch reports its counts as one sentence', async ({ page }) => {
  await page.goto('/?preview-desktop&sample');
  await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
  const dialog = page.getByRole('dialog');
  // The sample's dip starts unticked, as every row the Advice column says to
  // wait on does; tick it so the batch sends more than one row.
  await dialog.getByRole('checkbox', { name: /^Include Arcane Energize/ }).check();
  await dialog.getByRole('button', { name: /^Send \d+ listings$/ }).click();
  const lead = dialog.locator('p.lead').first();
  await expect(lead).toContainText(/\d+ created · \d+ updated\./);
  // Empty count blocks once left their whitespace in front of the full stop.
  expect((await lead.textContent())!.replace(/\s+/g, ' ')).not.toMatch(/ \./);
});

// The batch carries native holdings' share of each row, computed in the
// preview by the same WebAssembly the desktop runs: a fish under a keep rule
// keeps one copy of the fish, not one of each size, and a set takes its
// parts' copies.
async function sentItems(page: import('@playwright/test').Page) {
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeEnabled();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.sent = [];
    w.__TAURI__.core.invoke = (command: string, args: any) => {
      if (command === 'submit_plan') w.sent.push(...args.items);
      return original(command, args);
    };
  });
  await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: /^Send \d+ listings?$/ }).click();
  await expect(dialog.locator('p.lead').first()).toContainText(/created/);
  return page.evaluate(() => (window as any).sent as Array<{ slug: string; subtype: string | null; quantity: number }>);
}

test('a fish under a keep rule offers its copies per fish, not per size', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=sell-sizes');
  await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
  const keep = page.getByLabel('Copies of every item', { exact: true });
  await keep.fill('1');
  await page.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(page.getByRole('region', { name: 'What I’m keeping', exact: true })).toContainText('1 copy of each item');
  const sent = await sentItems(page);
  // Glappid: 6 small and 2 large. The one copy kept is the fish's, taken
  // from the small ones, so both large copies list; keeping one per size
  // offered one.
  expect(sent.find(item => item.slug === 'glappid' && item.subtype === 'large')?.quantity).toBe(2);
});

test('a set row takes its parts\' copies in the batch', async ({ page }) => {
  await pinSessionSetsMarket(page);
  await page.goto('/?preview-desktop&sample=session-sets');
  await page.locator('.sidebar').getByRole('button', { name: /^Sell/ }).click();
  const sent = await sentItems(page);
  const quantity = (slug: string) => sent.find(item => item.slug === slug)?.quantity;
  // One Pyrana Prime's worth of parts sells as the set; none is left to list alone.
  expect(quantity('pyrana_prime_set')).toBe(1);
  expect(quantity('pyrana_prime_barrel')).toBeUndefined();
  // Akbolto's parts sell for more than its set: each part lists every copy.
  expect(quantity('akbolto_prime_barrel')).toBe(5);
});

// Forty sellers within a few platinum of each other: the advice is about the
// price, so it stands where the price is set and leaves once it is matched.
test('a price above a crowded book is told the ask to match, in the review and in My orders', async ({ page }, testInfo) => {
  test.slow();
  await marketFile(page, (market) => {
    for (const slug of ['primed_flow', 'pyrana_prime_set']) market.items[slug] = { ...market.items[slug], price_basis: 'unit', avg: 90, low_sell: 88, low5_avg: 89, low20_avg: 92, sells: 40,
      top_buy: 70, buys: 9, vol: 120, median_now: 90, median_90d: 90, medians_7d: Array(7).fill(90), donch_top_90d: 110, donch_bot_90d: 70 };
  });
  for (const lang of ['en', 'de', 'ru']) for (const theme of ['light', 'dark'] as const) {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1200, height: 900 });
    await page.goto(`/?preview-desktop&sample&lang=${lang}`);
    const shot = async (name: string, width: number, height: number) => page.screenshot({ path: testInfo.outputPath(`${name}-${lang}-${theme}-${width}x${height}.png`) });
    const fits = () => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1);
    const sizes = [[1920, 1080], [1200, 900], [1200, 480], [320, 700]] as const;
    const line = (ask: number) => new RegExp(`20.*10.?%.*${ask}p`);

    const list = page.getByTestId('desktop-list').first();
    await expect(list).toBeEnabled();
    await list.click();
    const row = page.getByRole('dialog').locator('tbody tr').filter({ has: page.locator('input[type="checkbox"][aria-label*="Primed Flow"]') });
    const price = row.locator('input.price');
    await price.fill('95');
    await expect(row.getByText(line(88))).toBeVisible();
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height });
      await price.scrollIntoViewIfNeeded();
      expect(await fits(), `review ${lang} ${width}x${height}`).toBe(true);
      await shot('review', width, height);
    }
    await price.fill('88');
    await expect(row.getByText(line(88))).toHaveCount(0);
    await page.setViewportSize({ width: 1200, height: 900 });
    await page.keyboard.press('Escape');
    await page.getByRole('alertdialog').getByRole('button').last().click();

    await page.locator('.sidebar').getByRole('button').filter({ hasText: { en: 'My orders', de: 'Meine', ru: 'Мои' }[lang] }).first().click();
    const order = page.locator('.orders-table tbody tr').filter({ hasText: 'Pyrana Prime' });
    await order.locator('button.edit').click();
    await order.locator('.price-input').fill('95');
    await expect(order.locator('.health-cell').getByText(line(88))).toBeVisible();
    for (const [width, height] of sizes) {
      await page.setViewportSize({ width, height });
      await order.locator('.price-input').scrollIntoViewIfNeeded();
      expect(await fits(), `orders ${lang} ${width}x${height}`).toBe(true);
      await shot('orders', width, height);
    }
    await order.locator('.price-input').fill('88');
    await expect(order.locator('.health-cell').getByText(line(88))).toHaveCount(0);
  }
});
