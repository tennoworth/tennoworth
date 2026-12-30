import { expect, test } from '@playwright/test';
import { PINNED, pinSampleMarket } from './sample-market';

test.beforeEach(async ({ page }) => { await pinSampleMarket(page); });

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} Trade Session preserves review edits at wide, narrow and short sizes`, async ({ page }, info) => {
    const errors: string[] = [];
    page.on('pageerror', e => errors.push(e.message));
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=session');
    await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
    await expect(page.getByLabel('Trade budget')).toHaveValue('8');
    for (const intent of ['Fast Cash', 'Plat per Trade', 'Clear Inventory', 'Max Value']) {
      await page.getByRole('button', { name: new RegExp('^' + intent) }).click();
      await expect(page.getByRole('button', { name: new RegExp('^' + intent) })).toHaveAttribute('aria-pressed', 'true');
      await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeEnabled();
    }
    await page.getByRole('button', { name: /^Fast Cash/ }).click();
    await page.getByRole('button', { name: 'Review batch', exact: true }).click();
    const dialog = page.getByRole('dialog');
    await expect(dialog.getByText('Update visible order')).toBeVisible();
    const flow = dialog.locator('tbody tr').filter({ hasText: 'Primed Flow' });
    const price = flow.locator('input[type=number]').nth(2);
    await price.fill('99');
    await dialog.getByRole('button', { name: 'Refresh existing orders' }).click();
    await expect(price).toHaveValue('99');
    for (const [width, height] of [[1440, 900], [768, 600], [320, 480]]) {
      await page.setViewportSize({ width, height });
      await expect(price).toHaveValue('99');
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
      await dialog.locator('.scroll').evaluate(el => { el.scrollLeft = el.scrollWidth; });
      await page.screenshot({ path: info.outputPath(`review-${theme}-${width}.png`) });
    }
    // Escape after an edit asks first and keeps the edit until Discard.
    await page.keyboard.press('Escape');
    await expect(dialog.getByRole('button', { name: 'Keep editing' })).toBeFocused();
    await expect(price).toHaveValue('99');
    await dialog.getByRole('button', { name: 'Discard', exact: true }).click();
    await expect(dialog).not.toBeVisible();
    for (const [width, height] of [[1440, 900], [768, 600], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
      const region = page.getByRole('region', { name: /^Suggested listings/ });
      await region.focus();
      // The status bar's height reaches scroll-padding through a ResizeObserver,
      // which can fire after this scroll on the first frame of a new size.
      await expect.poll(async () => {
        await region.evaluate(el => el.scrollIntoView({ block: 'start' }));
        const header = await page.locator('.statusbar').boundingBox();
        const table = await region.boundingBox();
        return table!.y - (header!.y + header!.height);
      }).toBeGreaterThanOrEqual(-1);
      await region.evaluate(el => { el.scrollLeft = el.scrollWidth; });
      await page.screenshot({ path: info.outputPath(`session-${theme}-${width}.png`) });
    }
    expect(errors).toEqual([]);
  });
}

test('changed existing orders require another confirmation without losing edits', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session');
  await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
  await page.getByRole('button', { name: 'Review batch', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText('Update visible order')).toBeVisible();
  await page.evaluate(() => {
    const runtime = (window as unknown as { __TAURI__: { core: { invoke: (cmd: string, args?: unknown) => Promise<any> } } }).__TAURI__;
    const original = runtime.core.invoke;
    (window as any).submittedSessionPlans = [];
    runtime.core.invoke = async (cmd, args) => {
      if (cmd === 'submit_plan') (window as any).submittedSessionPlans.push(args);
      const response = await original(cmd, args);
      if (cmd === 'fetch_orders') response.orders.find((o: any) => o.id === 'preview-flow').platinum = 27;
      return response;
    };
  });
  const price = dialog.locator('tbody tr').filter({ hasText: 'Primed Flow' }).locator('input[type=number]').nth(2);
  await price.fill('99');
  await dialog.getByRole('button', { name: /^Send \d+ listings/ }).click();
  await expect(dialog.getByRole('alert')).toContainText('Existing orders changed');
  await expect(price).toHaveValue('99');
  expect(await page.evaluate(() => (window as any).submittedSessionPlans.length)).toBe(0);
  await dialog.getByRole('button', { name: /^Send \d+ listings/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).submittedSessionPlans.length)).toBe(1);
  const items = await page.evaluate(() => (window as any).submittedSessionPlans[0].items);
  expect(items.every((i: any) => i.session.budget === 8 && i.per_trade === 1 && i.visible === false)).toBe(true);
  expect(items.find((i: any) => i.slug === 'primed_flow').reviewed_order).toMatchObject({ state: 'existing', visible: true, platinum: 27 });
});

// A listing raised on the website after the plan was made: the review plans
// the batch again from the new listing, keeps what was typed on the other
// rows, and sends nothing in the click that found it.
test('a listing changed under the batch plans it again and holds that send', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session');
  await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
  await page.getByRole('button', { name: 'Review batch', exact: true }).click();
  const dialog = page.getByRole('dialog');
  await expect(dialog.getByText('Update visible order')).toBeVisible();
  const flow = dialog.locator('tbody tr').filter({ hasText: 'Primed Flow' });
  const other = dialog.locator('tbody tr').filter({ hasNotText: 'Primed Flow' }).first();
  const listedBefore = Number((await flow.innerText()).match(/(\d+) already listed/)?.[1]);
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI__;
    const original = runtime.core.invoke;
    (window as any).submittedSessionPlans = [];
    runtime.core.invoke = async (cmd: string, args: unknown) => {
      if (cmd === 'submit_plan') (window as any).submittedSessionPlans.push(args);
      const response = await original(cmd, args);
      if (cmd === 'fetch_orders') response.orders.find((o: any) => o.id === 'preview-flow').quantity -= 1;
      if (cmd === 'trade_session_state') {
        const copies = response.copies.primed_flow;
        copies.listed -= 1;
        copies.free += 1;
      }
      return response;
    };
  });
  const price = other.locator('input[type=number]').nth(2);
  await price.fill('99');
  await dialog.getByRole('button', { name: /^Send \d+ listings?/ }).click();
  await expect(dialog.getByText('A listing changed - plan updated. Check the batch, then send.')).toBeVisible();
  await expect(flow).toContainText(`${listedBefore - 1} already listed`);
  await expect(price).toHaveValue('99');
  expect(await page.evaluate(() => (window as any).submittedSessionPlans.length)).toBe(0);
  await dialog.getByRole('button', { name: /^Send \d+ listings?/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).submittedSessionPlans.length)).toBe(1);
  const items = await page.evaluate(() => (window as any).submittedSessionPlans[0].items);
  expect(items.find((i: any) => i.slug === 'primed_flow').reviewed_order).toMatchObject({ state: 'existing', quantity: listedBefore - 1 });
});

test('bulk review separates unit asks from existing and proposed lot totals', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session');
  await page.getByRole('button', { name: /^Max Value/ }).click();
  await page.getByRole('button', { name: 'Review batch', exact: true }).click();
  const dialog = page.getByRole('dialog');
  const arcane = dialog.locator('tbody tr').filter({ hasText: 'Arcane Energize' });
  await expect(arcane).toContainText('Update visible order');
  await expect(arcane).toContainText('8p');
  await expect(arcane).toContainText('48p');
  await arcane.locator('input[type=number]').nth(2).fill('9');
  await expect(arcane).toContainText('54p');
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI__;
    const original = runtime.core.invoke;
    (window as any).submittedSessionPlans = [];
    runtime.core.invoke = async (cmd: string, args: unknown) => {
      if (cmd === 'submit_plan') (window as any).submittedSessionPlans.push(args);
      return original(cmd, args);
    };
  });
  await dialog.getByRole('button', { name: /^Send \d+ listings/ }).click();
  await expect.poll(() => page.evaluate(() => (window as any).submittedSessionPlans.length)).toBe(1);
  const items = await page.evaluate(() => (window as any).submittedSessionPlans[0].items);
  expect(items.find((i: any) => i.slug === 'arcane_energize')).toMatchObject({
    platinum: 9, per_trade: 6,
    reviewed_order: { state: 'existing', platinum: 48, per_trade: 6, visible: true },
  });
});

// A send keeps an order's visibility, so copies added to a hidden listing
// would spend trades on copies nobody can buy: the item is left out, saying why.
test('an item listed on a hidden order is left out of the batch with why', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session');
  await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeEnabled();
  await page.evaluate(() => {
    const runtime = (window as any).__TAURI__;
    const original = runtime.core.invoke;
    runtime.core.invoke = async (cmd: string, args: unknown) => {
      const response = await original(cmd, args);
      if (cmd === 'trade_session_state') response.copies.arcane_energize.hidden = true;
      return response;
    };
  });
  // Coming back on screen rereads the session at once; the bound below is well
  // under the 10 s poll, so only that reread can pass it.
  const sidebar = page.locator('.sidebar');
  await sidebar.getByRole('button', { name: /^Sell/ }).click();
  await sidebar.getByRole('button', { name: 'Trade Session', exact: true }).click();
  await page.getByRole('button', { name: /^Max Value/ }).click();
  const excluded = page.locator('.session-batch details').filter({ hasText: /not included/ });
  await excluded.locator('summary').click({ timeout: 3_000 });
  await expect(excluded).toContainText('Arcane Energize: Hidden on warframe.market - show it in My orders.', { timeout: 3_000 });
});

for (const scenario of ['zero-trades', 'unknown-trades']) {
  test(`${scenario} cannot hand off a current-day batch`, async ({ page }) => {
    await page.goto(`/?preview-desktop&sample=${scenario}`);
    await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
    await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
    await expect(page.getByText(scenario === 'zero-trades' ? /No trades left today/ : 'Trade allowance unknown', { exact: scenario !== 'zero-trades' })).toBeVisible();
    // The budget hint never reads "Up to 0" and the disabled button says why.
    await expect(page.getByText(/Up to 0/)).toHaveCount(0);
    if (scenario === 'unknown-trades') await expect(page.getByText("Scan the game to read today's trades left.")).toBeVisible();
  });
}

// An empty batch leads with the reason that kept the items out, where the
// player is looking, instead of a list of things to try.
test('an empty batch says what kept the items out', async ({ page }) => {
  // The shipped snapshot, with the two items that could be listed at lows the
  // default mode waits out.
  await page.unrouteAll();
  await page.route('**/market.json', async route => {
    const market = await (await route.fetch()).json();
    market.items.arcane_energize = PINNED.arcane_energize;
    Object.assign(market.items.ivara_prime_neuroptics_blueprint, { median_now: 5, median_90d: 8, donch_top_90d: 9, donch_bot_90d: 5 });
    await route.fulfill({ json: market });
  });
  await page.goto('/?preview-desktop&sample=few-trades');
  await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
  const batch = page.locator('.session-batch');
  await expect(batch).toContainText(/Nothing to list\. The \d+ items left out say why below\./);
  // The list is open, so the real reason is in view without a click.
  await expect(batch.locator('details li', { hasText: 'Primed Flow' })).toBeVisible();
  await expect(batch.locator('details li', { hasText: 'Primed Flow' })).toContainText('listing already takes 5 of the 3 trades left today');
});

test('Top picks recount their trades when warframe.market locks', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=few-trades');
  const sidebar = page.locator('.sidebar');
  await sidebar.getByRole('button', { name: /^Sell/ }).click();
  await expect(page.locator('tr.pick-cut')).toHaveCount(1);
  // The per-trade price follows the snapshot; the trade count is the point.
  await expect(page.getByText(/^4 trades · \d+p per trade$/)).toBeVisible();
  await sidebar.getByRole('button', { name: /^Settings/ }).click();
  const account = page.locator('#settings-account');
  await account.getByRole('button', { name: 'Sign out', exact: true }).click();
  await account.getByRole('button', { name: 'Sign out now', exact: true }).click();
  // Signed out, Sell becomes the estimated Opportunities view over the same picks.
  await sidebar.getByRole('button', { name: /^Opportunities/ }).click();
  // Bulk status is unknown again: ranges, and no guessed divider.
  await expect(page.getByText('1–4 trades')).toBeVisible();
  await expect(page.locator('tr.pick-cut')).toHaveCount(0);
});

// Sell offers estimates while the account is closed; the session read the same
// scan as "0 listings" and "Nothing to list".
for (const [sample, step, theme] of [['logged-out', 'Sign in to warframe.market', 'light'], ['locked', 'Unlock warframe.market', 'dark']] as const) {
  test(`${sample}: the batch goes on estimates and cannot be reviewed`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto(`/?preview-desktop&sample=${sample}`);
    await page.locator('.sidebar').getByRole('button', { name: 'Trade Session', exact: true }).click();
    const batch = page.getByRole('region', { name: 'Suggested batch' });
    await expect(batch.getByRole('heading', { name: /^[1-9]\d* listings? · [1-9]\d*p estimated potential$/ })).toBeVisible();
    await expect(batch.getByText(/^About [1-9]\d* new trades?$/)).toBeVisible();
    await expect(batch).toContainText('estimated sellable');
    await expect(batch).not.toContainText(/Nothing to list|confirmed sellable \/|already listed/);
    await expect(batch.getByRole('button', { name: step })).toBeVisible();
    await expect(batch.getByText('Orders not read - live listings not included')).toBeVisible();
    await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
    for (const [width, height] of [[1200, 480], [1920, 1080], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
      await batch.scrollIntoViewIfNeeded();
      await page.screenshot({ path: info.outputPath(`estimates-${theme}-${width}.png`) });
    }
  });
}
