import { readFileSync } from 'node:fs';
import { expect, test, type Locator, type Page } from '@playwright/test';
import { pickOption } from '../pick-option';
import { marketFile } from './market-file';

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} protection reserves recipe quantities and preserves unsaved edits`, async ({ page }, info) => {
    const errors: string[] = [];
    page.on('pageerror', error => errors.push(error.message));
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=protection');
    await page.getByText('Quantity details', { exact: true }).click();
    await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
    await pickOption(page.getByRole('combobox', { name: 'Keep parts for a set', exact: true }), 'akbolto_prime_set');
    await pickOption(page.getByRole('combobox', { name: 'Item to keep', exact: true }), 'akbolto_prime_barrel');
    const barrel = page.getByRole('spinbutton', { name: 'Copies of Akbolto Prime Barrel to keep', exact: true });
    await expect(barrel).toHaveValue('1');
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      await expect(page.getByRole('combobox', { name: 'Keep parts for a set', exact: true })).toHaveAttribute('data-value', 'akbolto_prime_set');
      await expect(barrel).toHaveValue('1');
      await page.getByRole('button', { name: 'Save keep rules', exact: true }).scrollIntoViewIfNeeded();
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`protection-${theme}-${width}.png`) });
    }
    await page.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    const row = page.getByRole('region', { name: 'Inventory allocation' }).locator('tbody tr').filter({ hasText: 'Akbolto Prime Barrel' });
    await expect(row.locator('td')).toHaveText(['Akbolto Prime Barrel', '5', '3', '0', '2']);
    await page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Recheck quantities', exact: true }).click();
    await expect(row.locator('td')).toHaveText(['Akbolto Prime Barrel', '5', '3', '0', '2']);
    expect(errors).toEqual([]);
  });
}

/** The Keep editor on the protection sample, with the strip that sums up what is saved. */
async function openKeep(page: Page, sample = 'protection') {
  await page.goto(`/?preview-desktop&sample=${sample}`);
  const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
  await expect(summary).toContainText('0 copies of each item');
  await summary.getByRole('button', { name: 'Change what I keep', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  return {
    summary, dialog,
    copies: dialog.getByLabel('Copies of every item'),
    item: dialog.getByRole('combobox', { name: 'Item to keep', exact: true }),
    extra: (name: string) => dialog.getByRole('spinbutton', { name: `Copies of ${name} to keep`, exact: true }),
    save: dialog.getByRole('button', { name: 'Save keep rules', exact: true }),
    cancel: dialog.getByRole('button', { name: 'Cancel', exact: true }),
    reopen: () => summary.getByRole('button', { name: 'Change what I keep', exact: true }).click(),
  };
}

test('choosing an item keeps it at once, and choosing it again leads to its quantity', async ({ page }) => {
  const { summary, dialog, item, extra, save, reopen } = await openKeep(page);
  const barrel = extra('Akbolto Prime Barrel');
  await pickOption(item, 'akbolto_prime_barrel');
  await expect(barrel).toHaveValue('1');
  // The number is selected, so typing replaces it.
  await expect(barrel).toBeFocused();
  await page.keyboard.type('3');
  await expect(barrel).toHaveValue('3');
  await pickOption(item, 'primed_flow');
  await expect(extra('Primed Flow')).toBeFocused();
  await expect(barrel).toHaveValue('3');
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('2 item rules');
  await summary.getByText('Quantity details', { exact: true }).click();
  const row = page.getByRole('region', { name: 'Inventory allocation' }).locator('tbody tr').filter({ hasText: 'Akbolto Prime Barrel' });
  await expect(row.locator('td')).toHaveText(['Akbolto Prime Barrel', '5', '3', '0', '2']);

  await reopen();
  await expect(barrel).toHaveValue('3');
  await pickOption(item, 'akbolto_prime_barrel');
  await expect(barrel).toHaveCount(1);
  await expect(barrel).toHaveValue('3');
  await expect(barrel).toBeFocused();
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(row.locator('td').nth(2)).toHaveText('3');
});

// The preview's quantities are native holdings' own.
test('an item picked while every copy was kept is still kept once the count of every item drops', async ({ page }) => {
  const { summary, copies, item, extra, save, reopen } = await openKeep(page);
  await copies.fill('5');
  await pickOption(item, 'akbolto_prime_barrel');
  await expect(extra('Akbolto Prime Barrel')).toHaveValue('5');
  await save.click();
  await expect(summary).toContainText('5 copies of each item');
  await reopen();
  await copies.fill('0');
  await save.click();
  await expect(summary).toContainText('0 copies of each item');
  await summary.getByText('Quantity details', { exact: true }).click();
  const cells = page.getByRole('region', { name: 'Inventory allocation' }).locator('tbody tr').filter({ hasText: 'Akbolto Prime Barrel' }).locator('td');
  await expect(cells.nth(1)).toHaveText('5');
  await expect(cells.nth(2)).toHaveText('5');
  await expect(cells.nth(4)).toHaveText('0');
});

test('several items are added in a row with the keyboard, and a held Enter saves nothing', async ({ page }) => {
  const { summary, dialog, item, extra, save } = await openKeep(page);
  const search = dialog.getByRole('searchbox', { name: 'Find an owned item' });
  await search.focus();
  for (const [typed, name, count] of [['akbolto', 'Akbolto Prime Barrel', '3'], ['primed', 'Primed Flow', '2']] as const) {
    await page.keyboard.type(typed);
    await page.keyboard.press('Tab');
    await expect(item).toBeFocused();
    await page.keyboard.press('Enter');
    await page.keyboard.press('ArrowDown');
    await page.keyboard.down('Enter');
    await expect(extra(name)).toBeFocused();
    await page.keyboard.down('Enter');
    await page.keyboard.down('Enter');
    await page.keyboard.up('Enter');
    await expect(extra(name)).toBeFocused();
    await page.keyboard.type(count);
    await page.keyboard.press('Enter');
    // The search is selected, so typing starts the next one.
    await expect(search).toBeFocused();
    await expect(search).toBeInViewport({ ratio: 1 });
  }
  await expect(summary).toContainText('0 item rules');
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('2 item rules');
});

test('scrolling over a focused number moves the dialog, not the number', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  const { dialog, item, extra, copies } = await openKeep(page);
  await pickOption(item, 'akbolto_prime_barrel');
  for (const field of [extra('Akbolto Prime Barrel'), copies]) {
    await field.fill('10');
    const top = () => dialog.evaluate(node => node.scrollTop);
    for (const by of [-40, 40]) {
      // Room to move: the field at the edge the scroll comes from.
      await field.evaluate((node, block) => node.scrollIntoView({ block }), by < 0 ? 'start' as const : 'end' as const);
      await field.hover();
      const from = await top();
      await page.mouse.wheel(0, by);
      await expect.poll(async () => Math.sign(await top() - from)).toBe(Math.sign(by));
      await expect(field).toHaveValue('10');
    }
  }
});

// Chromium sends wheels that cannot be cancelled while the page still scrolls;
// on Sell a turn straight back is one.
test('turning the wheel back and forth over a number leaves it alone, and keeps what is typed', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=protection');
  await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
  await page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Change what I keep' }).click();
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  await pickOption(dialog.getByRole('combobox', { name: 'Item to keep', exact: true }), 'akbolto_prime_barrel');
  const rule = dialog.getByRole('spinbutton', { name: 'Copies of Akbolto Prime Barrel to keep', exact: true });
  await expect(rule).toBeFocused();
  for (const [field, first] of [[dialog.getByLabel('Copies of every item'), 1], [rule, -1]] as const) {
    const turn = async (typed?: string) => {
      await field.evaluate(node => node.scrollIntoView({ block: 'center' }));
      await field.hover();
      await Promise.all([...[1, -1, 1, -1, 1, -1].map(way => page.mouse.wheel(0, way * first * 20)), ...(typed ? [page.keyboard.type(typed)] : [])]);
      // The scroll has run out, and any step with it.
      await page.waitForTimeout(400);
    };
    await field.fill('10');
    for (let times = 0; times < 3; times++) await turn();
    await expect(field).toHaveValue('10');
    await field.press('End');
    await turn('5');
    await expect(field).toHaveValue('105');
  }
});

test('scrolling over a number in a dialog that fits leaves the page behind it still', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 1000 });
  await page.goto('/?preview-desktop&sample=protection-nothing-kept');
  await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
  const behind = page.locator('#workspace');
  await page.locator('.keep-nudge').getByRole('button', { name: 'Change what I keep' }).click();
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  const copies = dialog.getByLabel('Copies of every item');
  await copies.focus();
  expect(await dialog.evaluate(node => node.scrollHeight <= node.clientHeight)).toBe(true);
  const from = await behind.evaluate(node => node.scrollTop);
  expect(await behind.evaluate(node => node.scrollHeight - node.clientHeight)).toBeGreaterThan(from + 80);
  await copies.hover();
  await page.mouse.wheel(0, 40);
  // Two frames, so a scroll would have landed.
  await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  expect(await behind.evaluate(node => node.scrollTop)).toBe(from);
  await expect(copies).toHaveValue('1');
});

test('the card stays away from a player who keeps an item or the parts of a set', async ({ page }) => {
  // Up to 720px tall the card stands in for the strip's own button.
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&sample=protection-nothing-kept');
  await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
  const card = page.locator('.keep-nudge');
  const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  const change = async (edit: () => Promise<void>) => {
    await summary.getByRole('button', { name: 'Change what I keep' }).click();
    await edit();
    await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    await expect(dialog).toBeHidden();
    await expect(summary).toContainText('0 copies of each item');
  };
  await expect(card).toBeVisible();
  await change(() => pickOption(dialog.getByRole('combobox', { name: 'Item to keep', exact: true }), 'akbolto_prime_barrel'));
  await expect(card).toHaveCount(0);
  await change(() => dialog.getByRole('button', { name: 'Remove Akbolto Prime Barrel' }).click());
  await expect(card).toBeVisible();
  await change(() => pickOption(dialog.getByRole('combobox', { name: 'Keep parts for a set', exact: true }), 'akbolto_prime_set'));
  await expect(card).toHaveCount(0);
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} the suggestion says nothing is kept, and stores 1 only on Save`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=protection-nothing-kept');
    await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
    const card = page.locator('.keep-nudge');
    await expect(card).toContainText('Nothing is being kept');
    await expect(card).toContainText('may offer your last copy of anything');
    const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    const copies = dialog.getByLabel('Copies of every item');
    const open = card.getByRole('button', { name: 'Change what I keep' });
    await open.click();
    await expect(copies).toHaveValue('1');
    await expect(copies).toHaveAccessibleDescription(/A suggestion, not saved yet/);
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`suggested-${theme}-${width}.png`) });
    }
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(summary).toContainText('0 copies of each item');
    await expect(open).toBeFocused();
    await summary.getByRole('button', { name: 'Change what I keep' }).click();
    await expect(copies).toHaveValue('0');
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
    await open.click();
    await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    await expect(summary).toContainText('1 copy of each item');
    await expect(card).toHaveCount(0);
    // The button went with the card; the strip's takes the cursor.
    await expect(summary.getByRole('button', { name: 'Change what I keep' })).toBeFocused();
  });
}

test('Save stays open on a rule without a whole quantity, and 0 lets the rule go', async ({ page }) => {
  const { summary, dialog, item, extra, save, reopen } = await openKeep(page);
  await page.setViewportSize({ width: 320, height: 480 });
  await pickOption(item, 'akbolto_prime_barrel');
  await pickOption(item, 'primed_flow');
  // The rule just added is in sight, whatever else the dialog holds.
  await expect(extra('Primed Flow')).toBeInViewport({ ratio: 1 });
  const barrel = extra('Akbolto Prime Barrel');
  for (const bad of ['', '1.5', '-1', '1000001']) {
    await barrel.fill(bad);
    await save.click();
    await expect(dialog.getByRole('alert')).toHaveText('Choose a whole quantity from 0 to 1000000.');
    await expect(dialog.getByRole('alert')).toBeInViewport({ ratio: 1 });
    await expect(barrel).toBeFocused();
    await expect(barrel).toHaveAttribute('aria-invalid', 'true');
  }
  await expect(summary).toContainText('0 item rules');
  await barrel.fill('2');
  await expect(dialog.getByRole('alert')).toHaveCount(0);
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('2 item rules');
  await reopen();
  await barrel.fill('0');
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('1 item rule');
});

test('a rule removed or cancelled does not come back', async ({ page }) => {
  const { summary, dialog, item, save, cancel, reopen } = await openKeep(page);
  await pickOption(item, 'akbolto_prime_barrel');
  await dialog.getByRole('button', { name: 'Remove Akbolto Prime Barrel', exact: true }).click();
  await expect(item).toBeFocused();
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('0 item rules');

  await reopen();
  await pickOption(item, 'akbolto_prime_barrel');
  await cancel.click();
  await reopen();
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('0 item rules');
});

// warframe.market can take minutes to answer; the rules are stored already.
test('Save closes the editor while the quantities are still being read, and nothing is offered on old ones', async ({ page }) => {
  const { summary, dialog, copies, save } = await openKeep(page);
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'protection_state' ? new Promise(() => {}) : original(command, args);
  });
  await copies.fill('1');
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('1 copy of each item');
  await expect(summary).toContainText('Checking quantities…');
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true }).and(page.locator(':enabled'))).toHaveCount(0);
});

test('Filters leads to the Keep editor and back', async ({ page }) => {
  const { summary, dialog, copies, save, cancel } = await openKeep(page);
  await cancel.click();
  await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
  for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]] as const) {
    await page.setViewportSize({ width, height });
    const filters = page.locator('.filter-disclosure');
    await filters.locator('summary').click();
    const open = filters.getByRole('button', { name: 'Change what I keep', exact: true });
    await open.click();
    await expect(dialog).toBeVisible();
    await copies.fill(String(height === 900 ? 2 : width));
    await save.click();
    await expect(dialog).not.toBeVisible();
    await expect(open).toBeFocused();
    await filters.getByRole('button', { name: 'Close filters', exact: true }).click();
  }
  await expect(summary).toContainText('320 copies of each item');
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a rule for an item off the market says so and is no conflict`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=protection-item-dropped');
    const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    await expect(summary).toContainText('✓ Applied');
    await expect(page.getByText('Some keep rules or existing listings exceed')).toHaveCount(0);
    await summary.getByText('Quantity details', { exact: true }).click();
    await expect(summary.getByRole('listitem')).toHaveText(['retired_prime_barrel: not on the market now. Your rule to keep 4 stays saved.']);
    await summary.getByRole('button', { name: 'Change what I keep', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    const row = dialog.getByRole('listitem').filter({ hasText: 'Retired Prime Barrel' });
    await expect(row).toContainText('×4');
    await expect(row).toContainText('Not on the market now, so there is nothing to list. The rule stays saved.');
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await row.scrollIntoViewIfNeeded();
      await page.screenshot({ path: info.outputPath(`item-dropped-${theme}-${width}.png`) });
    }
    await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    await expect(dialog).not.toBeVisible();
    await expect(summary).toContainText('2 item rules');
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} an unreadable copies count can be set again, 0 included, and keeps the saved rules`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=protection-count-unreadable');
    await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    const copies = dialog.getByLabel('Copies of every item');
    const save = dialog.getByRole('button', { name: 'Save keep rules', exact: true });
    // Unknown is not 0: the player says how many.
    await expect(copies).toHaveValue('');
    // One unreadable setting hides nothing of the other.
    await expect(dialog.getByRole('spinbutton', { name: 'Copies of Primed Flow to keep' })).toHaveValue('2');
    await expect(dialog.locator('[data-tone="bad"]')).toHaveText('Your saved number of copies cannot be read, and listing waits until you set it again.');
    await expect(dialog.getByRole('checkbox', { name: 'Replace my saved item rules and crafting goal' })).toHaveCount(0);
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
      expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`count-unreadable-${theme}-${width}.png`) });
    }
    await save.click();
    await expect(copies).toBeFocused();
    await copies.fill('0');
    await save.click();
    await expect(dialog).not.toBeVisible();
    const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    await expect(summary).toContainText('0 copies of each item');
    await expect(summary).toContainText('1 item rule');
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} saved rules that cannot be read are replaced only on request`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=protection-rules-unreadable');
    await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    const replace = dialog.getByRole('checkbox', { name: 'Replace my saved item rules and crafting goal' });
    await expect(replace).not.toBeChecked();
    // Said once, with the choice beside it.
    await expect(dialog.locator('[data-tone="bad"]')).toHaveCount(1);
    await expect(dialog.getByRole('combobox')).toHaveCount(0);
    await replace.check();
    const item = dialog.getByRole('combobox', { name: 'Item to keep', exact: true });
    await pickOption(item, 'primed_flow');
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
      expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`rules-unreadable-${theme}-${width}.png`) });
    }
    await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    await expect(dialog).not.toBeVisible();
    await expect(page.getByRole('region', { name: 'What I’m keeping', exact: true })).toContainText('1 item rule');
  });
}

// Two rank 10 Primed Flow, one of them equipped, and six unranked.
const rankedPrices = (page: Page) => marketFile(page, market => {
  const tier = (price: number) => ({ avg: price, low_sell: price, low5_avg: price, low20_avg: price, top_buy: price - 10, vol: 120, buys: 8, sells: 40, median_now: price, median_90d: price });
  market.items.primed_flow = { ...market.items.primed_flow, ...tier(30), max_rank: 10, ranked: { rank: 10, ...tier(90) } };
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} ranked copies are kept only once the player says so`, async ({ page }, info) => {
    await rankedPrices(page);
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.goto('/?preview-desktop&sample=sell-ranked');
    await page.locator('.sidebar').getByRole('button', { name: /^(Sell|Opportunities)/ }).click();
    const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    const copies = dialog.getByLabel('Copies of every item');
    const ranked = dialog.getByRole('checkbox', { name: 'Also keep ranked mods and arcanes', exact: true });
    const open = () => summary.getByRole('button', { name: 'Change what I keep' }).click();
    const save = async () => {
      await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
      await expect(dialog).toBeHidden();
    };
    const picks = page.locator('.picks');
    const flow = picks.getByRole('row').filter({ hasText: 'Primed Flow · rank 10' });
    await summary.getByText('Quantity details', { exact: true }).click();
    const cells = (name: string) => page.getByRole('region', { name: 'Inventory allocation' }).getByRole('row').filter({ has: page.getByRole('cell', { name, exact: true }) }).getByRole('cell');

    await open();
    await expect(ranked).not.toBeChecked();
    await expect(ranked).toHaveAccessibleDescription(/Neither this number nor an item rule protects ranked mods and arcanes/);
    await copies.fill('2');
    await save();
    await expect(summary).toContainText('2 copies of each item · ');
    await expect(cells('Primed Flow · rank 10')).toHaveText(['Primed Flow · rank 10', '2', '1', '0', '1']);
    await expect(cells('Primed Flow')).toHaveText(['Primed Flow', '6', '2', /./, /./]);
    await expect(flow).toBeVisible();

    await open();
    await ranked.check();
    await expect(ranked).toHaveAccessibleDescription(/^This many ranked copies of each mod and arcane are kept as well/);
    for (const [width, height] of [[1920, 1080], [1200, 480], [320, 480]] as const) {
      await page.setViewportSize({ width, height });
      await expect(ranked).toBeChecked();
      await ranked.scrollIntoViewIfNeeded();
      expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
      expect((await dialog.locator('.ui-setting-check').first().boundingBox())!.height).toBeGreaterThanOrEqual(24);
      await page.screenshot({ path: info.outputPath(`ranked-${theme}-${width}.png`) });
    }
    await page.setViewportSize({ width: 1440, height: 900 });
    await dialog.getByRole('button', { name: 'Cancel', exact: true }).click();
    await expect(cells('Primed Flow · rank 10').nth(2)).toHaveText('1');

    // One equipped and one spare are the two ranked copies kept; the unranked
    // ones keep their own two.
    await open();
    await expect(ranked).not.toBeChecked();
    await ranked.check();
    await save();
    await expect(summary).toContainText('2 copies of each item, plus 2 ranked copies of each mod and arcane');
    await expect(cells('Primed Flow · rank 10')).toHaveText(['Primed Flow · rank 10', '2', '2', '0', '0']);
    await expect(cells('Primed Flow')).toHaveText(['Primed Flow', '6', '2', /./, /./]);
    await expect(flow).toHaveCount(0);

    // With one kept, the equipped copy is that one and the spare may be sold.
    await open();
    await expect(ranked).toBeChecked();
    await copies.fill('1');
    await save();
    await expect(cells('Primed Flow · rank 10')).toHaveText(['Primed Flow · rank 10', '2', '1', '0', '1']);
    await expect(flow).toBeVisible();

    // The number is what is kept, so at 0 the box alone keeps nothing.
    await open();
    await copies.fill('0');
    await expect(ranked).toHaveAccessibleDescription('Copies of every item is 0, so this keeps no ranked copies yet. Set it to 1 or more.');
  });
}

test('an unreadable choice for ranked copies holds listing until it is saved again', async ({ page }, info) => {
  await page.goto('/?preview-desktop&sample=protection-ranked-unreadable');
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true }).and(page.locator(':enabled'))).toHaveCount(0);
  await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  const ranked = dialog.getByRole('checkbox', { name: 'Also keep ranked mods and arcanes', exact: true });
  await expect(ranked).toBeChecked();
  await expect(dialog.locator('[data-tone="bad"]')).toHaveText(/^Your saved choice for ranked mods and arcanes cannot be read/);
  for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]] as const) {
    await page.setViewportSize({ width, height });
    expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth + 1)).toBe(true);
    await page.screenshot({ path: info.outputPath(`ranked-unreadable-${width}.png`) });
  }
  await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Change what I keep' }).click();
  await expect(ranked).toBeChecked();
  await expect(dialog.locator('[data-tone="bad"]')).toHaveCount(0);
});

test('the copies of every item apply on Save, and Cancel and Escape discard them', async ({ page }) => {
  const errors: string[] = [];
  page.on('pageerror', error => errors.push(error.message));
  const { summary, dialog, copies, save, cancel, reopen } = await openKeep(page);
  for (const leave of [() => cancel.click(), () => page.keyboard.press('Escape')]) {
    await copies.fill('2');
    await copies.press('Tab');
    await leave();
    await expect(dialog).not.toBeVisible();
    await expect(summary).toContainText('0 copies of each item');
    await reopen();
    await expect(copies).toHaveValue('0');
  }
  for (const bad of ['1000001', '', '1.5']) {
    await copies.fill(bad);
    await save.click();
    await expect(dialog.getByRole('alert')).toHaveText('Choose a whole quantity from 0 to 1000000.');
    await expect(copies).toBeFocused();
    await expect(copies).toHaveAttribute('aria-invalid', 'true');
  }
  await copies.fill('2');
  await save.click();
  await expect(dialog).not.toBeVisible();
  await expect(summary).toContainText('2 copies of each item');
  expect(errors).toEqual([]);
});

test('a saved change reaches Sell, Set picks, Trade Session and Baro', async ({ page }) => {
  const { summary, copies, save } = await openKeep(page);
  await copies.fill('2');
  await save.click();
  await expect(summary).toContainText('2 copies of each item');
  const nav = page.locator('.sidebar');
  for (const view of [/^(Sell|Opportunities)/, /^Set picks/, /^Trade Session/, /^Baro\b/]) {
    await nav.getByRole('button', { name: view }).click();
    const strip = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    await expect(strip).toContainText('2 copies of each item');
    await strip.getByText('Quantity details', { exact: true }).click();
    const row = strip.locator('tbody tr').filter({ hasText: 'Akbolto Prime Barrel' });
    await expect(row.locator('td')).toHaveText(['Akbolto Prime Barrel', '5', '2', '0', '3']);
    await strip.getByText('Quantity details', { exact: true }).click();
  }
});

test('a failed save retains the protection draft', async ({ page }) => {
  await page.setViewportSize({ width: 1200, height: 480 });
  await page.goto('/?preview-desktop&sample=protection-save-error');
  await page.getByText('Quantity details', { exact: true }).click();
  await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
  await pickOption(page.getByRole('combobox', { name: 'Keep parts for a set', exact: true }), 'akbolto_prime_set');
  await page.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Sample protection save failed');
  await expect(page.getByRole('alert')).toBeInViewport({ ratio: 1 });
  await expect(page.getByRole('combobox', { name: 'Keep parts for a set', exact: true })).toHaveAttribute('data-value', 'akbolto_prime_set');
  // Neither setting was stored, and Cancel drops the draft and its error.
  await page.getByLabel('Copies of every item').fill('4');
  await page.getByRole('button', { name: 'Save keep rules', exact: true }).click();
  await expect(page.getByRole('alert')).toContainText('Sample protection save failed');
  await expect(page.getByLabel('Copies of every item')).toHaveValue('4');
  await page.getByRole('button', { name: 'Cancel', exact: true }).click();
  const summary = page.getByRole('region', { name: 'What I’m keeping', exact: true });
  await expect(summary).toContainText('0 copies of each item');
  await expect(summary).toContainText('No saved crafting goal');
  await expect(page.getByRole('alert')).toHaveCount(0);
});

test('unavailable current orders never imply zero listed copies', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=protection-error');
  await page.getByText('Quantity details', { exact: true }).click();
  await expect(page.getByRole('region', { name: 'Inventory allocation' })).toContainText('Unknown');
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} scan-only opportunities preserve unknown listing quantities`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=logged-out');
    await page.getByRole('button', { name: /^Opportunities\s/ }).click();
    const summary = page.getByRole('group', { name: 'Sell summary' });
    await expect(summary).toContainText('Estimated value');
    await expect(summary.locator('.cell').filter({ hasText: 'Opportunities' })).not.toContainText('0');
    await expect(page.getByRole('status', { name: 'Estimated guidance' })).toBeVisible();
    await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toHaveCount(0);
    const listButtons = page.getByRole('button', { name: 'List', exact: true });
    for (const button of await listButtons.all()) await expect(button).toBeDisabled();
    for (const [width, height] of [[1440, 900], [1200, 480], [768, 600], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth + 1)).toBe(true);
      await page.screenshot({ path: info.outputPath(`scan-estimates-${theme}-${width}.png`) });
    }
    await page.getByText('Quantity details', { exact: true }).click();
    await expect(page.getByRole('region', { name: 'Inventory allocation' })).toContainText('Unknown');
    // Signed out, the check names the step it starts with.
    await page.getByTestId('desktop-list-check').filter({ hasText: 'Sign in to warframe.market' }).click();
    await expect(page.getByRole('dialog')).toBeVisible();

    await page.goto('/?preview-desktop&sample=protection');
    await page.getByRole('button', { name: /^Sell\s/ }).click();
    await expect(summary).toContainText('Sellable');
    await expect(page.getByRole('status', { name: 'Estimated guidance' })).toHaveCount(0);

    await page.goto('/?preview-desktop&sample=protection-error');
    await page.getByRole('button', { name: /^Opportunities\s/ }).click();
    await expect(summary).toContainText('Estimated value');
    await expect(page.getByRole('status', { name: 'Estimated guidance' })).toBeVisible();
  });
}

test('protection failures hide estimates and successful listing checks enable review', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=logged-out');
  await page.getByRole('button', { name: /^Opportunities\s/ }).click();
  await page.getByText('Quantity details', { exact: true }).click();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.allocationMode = 'failure';
    w.__TAURI__.core.invoke = async (command: string, args: any) => {
      if (command === 'wfm_auth_status' && w.allocationMode === 'checked') return { logged_in: true, unlocked: true };
      if (command === 'protection_state') {
        if (w.allocationMode === 'failure') throw new Error('Protection storage could not be read');
        const state = await original(command, args);
        const listable = Object.values(state.rows).filter((row: any) => row.identity === 'listable') as any[];
        if (w.allocationMode === 'invalid') {
          for (const row of Object.values(state.items) as any[]) row.estimated = null;
          for (const row of listable) row.estimated = null;
          state.unknown = listable.length;
        }
        if (w.allocationMode === 'checked') {
          for (const row of Object.values(state.items) as any[]) { row.available = row.estimated; row.listed = 0; }
          for (const row of listable) { row.free = row.estimated; row.own_listed = 0; }
          state.unchecked = 0;
          state.issues = [];
        }
        return state;
      }
      return original(command, args);
    };
  });
  const refresh = page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Recheck quantities', exact: true });
  for (const mode of ['failure', 'invalid']) {
    await page.evaluate(mode => { (window as any).allocationMode = mode; }, mode);
    await refresh.click();
    await expect(page.getByRole('group', { name: 'Sell summary' })).toContainText('Unavailable');
    await expect(page.getByRole('status', { name: 'Estimated guidance' })).toHaveCount(0);
    await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toHaveCount(0);
  }
  await page.evaluate(() => { (window as any).allocationMode = 'offline'; });
  await refresh.click();
  await expect(page.getByRole('status', { name: 'Estimated guidance' })).toBeVisible();
  await page.getByRole('button', { name: 'Trade Session', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
  await page.getByRole('button', { name: /^Opportunities\s/ }).click();
  await page.evaluate(() => { (window as any).allocationMode = 'checked'; });
  await page.getByTestId('desktop-list-check').filter({ hasText: 'Sign in to warframe.market' }).click();
  await expect(page.getByRole('status', { name: 'Estimated guidance' })).toHaveCount(0);
  await expect(page.getByRole('group', { name: 'Sell summary' })).toContainText('Sellable');
  await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toBeEnabled();
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} imported estimates use the restored count and cannot inherit scan authorization`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=logged-out');
    await page.getByText('Quantity details', { exact: true }).click();
    await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
    await pickOption(page.getByRole('combobox', { name: 'Item to keep', exact: true }), 'primed_flow');
    await page.getByRole('spinbutton', { name: 'Copies of Primed Flow to keep', exact: true }).fill('5');
    await page.getByRole('button', { name: 'Save keep rules', exact: true }).click();
    // The preview answers decrypt_snapshot with this passphrase's fixed payload;
    // the file only has to pass the dialog's synchronous envelope pre-screen.
    const fixture = JSON.parse(readFileSync(new URL('../../../tests/fixtures/encrypted-export/old-export.json', import.meta.url), 'utf8'));
    const backup = JSON.stringify(fixture.blob);
    await page.getByRole('button', { name: 'Refresh ▾', exact: true }).click();
    const chooser = page.waitForEvent('filechooser');
    await page.getByRole('button', { name: 'Restore…', exact: true }).click();
    await (await chooser).setFiles({ name: 'inventory.json', mimeType: 'application/json', buffer: Buffer.from(backup) });
    const dialog = page.getByRole('dialog').filter({ has: page.getByRole('heading', { name: 'Restore encrypted snapshot' }) });
    await dialog.getByLabel('Passphrase', { exact: true }).fill('review-test-passphrase');
    await dialog.getByRole('button', { name: 'Review restore', exact: true }).click();
    await dialog.getByRole('button', { name: 'Confirm restore', exact: true }).click();
    await expect(dialog).not.toBeVisible();
    const summary = page.getByRole('group', { name: 'Sell summary' });
    await expect(summary.locator('.cell').filter({ hasText: 'Opportunities' })).toContainText('0');
    await expect(summary.locator('.cell').filter({ hasText: 'Estimated value' })).toContainText('0');
    await expect(page.getByRole('region', { name: 'Inventory allocation' }).locator('tbody tr').filter({ hasText: 'Primed Flow' }).locator('td')).toHaveText(['Primed Flow', '1', '5', 'Unknown', '0 estimated']);
    await expect(page.getByRole('button', { name: 'List on WFM', exact: true })).toHaveCount(0);
    const stored = await page.evaluate(async () => JSON.parse(await (window as any).__TAURI__.core.invoke('get_setting', { key: 'last-owned-v2' })));
    expect(stored.nativeSnapshotId).toBeNull();
    await expect(page.getByRole('button', { name: 'Scan game', exact: true })).toBeVisible();
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1)).toBe(true);
      await summary.scrollIntoViewIfNeeded();
      await page.screenshot({ path: info.outputPath(`import-protection-${theme}-${width}.png`) });
    }
  });
}

test('missing allocation keeps known estimates while unavailable sets and scrap stay explicit', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=logged-out');
  await page.getByText('Quantity details', { exact: true }).click();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.missingAll = false;
    w.__TAURI__.core.invoke = async (command: string, args: any) => {
      const result = await original(command, args);
      if (command === 'protection_state') {
        // Native could not place these rows' copies.
        const unplaced = Object.entries(result.rows).filter(([, row]: [string, any]) => row.identity === 'listable' && (w.missingAll || row.slug === 'primed_flow'));
        for (const [, row] of unplaced as [string, any][]) { row.estimated = null; row.free = null; }
        result.unknown = unplaced.length;
        if (w.missingAll) result.items = {};
        else delete result.items.primed_flow;
      }
      return result;
    };
  });
  await page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Recheck quantities', exact: true }).click();
  await expect(page.getByText('Quantities unavailable for 1 item.', { exact: false })).toBeVisible();
  await expect(page.getByRole('group', { name: 'Sell summary' })).toContainText('Known estimated value');
  await expect(page.getByRole('group', { name: 'Sell summary' }).locator('.cell').filter({ hasText: 'Opportunities' })).not.toContainText('0');
  await page.evaluate(() => { (window as any).missingAll = true; });
  await page.getByRole('region', { name: 'What I’m keeping', exact: true }).getByRole('button', { name: 'Recheck quantities', exact: true }).click();
  await expect(page.getByRole('group', { name: 'Sell summary' })).toContainText('Unavailable');
  await page.getByRole('button', { name: /^Set picks/ }).click();
  await expect(page.getByText('Set recommendations will appear once quantities are available.')).toBeVisible();
  // The nav item's accessible name gains a "here" badge while Baro is
  // visiting, so match the label rather than the whole name.
  await page.getByRole('button', { name: /^Baro\b/ }).click();
  await expect(page.getByText(/Scrap quantities unavailable/)).toBeVisible();
  await expect(page.getByText(/Scrapping every spare/)).toHaveCount(0);
});

test('a changed native scan blocks an open review and retains its edits after rescanning', async ({ page }) => {
  // One of the suite's longest tests (10-30 s locally). Four CI workers sharing
  // four cores stretched one like it past the default limit, so all get triple.
  test.slow();
  await page.clock.install();
  await page.goto('/?preview-desktop&sample');
  await page.getByRole('button', { name: 'List on WFM', exact: true }).click();
  const dialog = page.getByRole('dialog');
  const price = dialog.locator('tbody tr').first().locator('input[type=number]').nth(1);
  await price.fill('99');
  await page.evaluate(async () => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    const stored = JSON.parse(await original('get_setting', { key: 'last-owned-v2' }));
    w.rescanned = false;
    w.__TAURI__.core.invoke = async (command: string, args: any) => {
      if (command === 'scan_inventory') { w.rescanned = true; return { inventory: '{}', snapshot_id: 2 }; }
      if (command === 'evaluate_domain' && args.request.operation === 'normalize_inventory') return { operation: 'normalize_inventory', result: { owned: stored.owned, flat_count: stored.owned.length, unresolved: {} } };
      const result = await original(command, args);
      if (command === 'protection_state') {
        result.snapshot_id = w.rescanned ? 2 : null;
        if (w.rescanned) {
          for (const row of Object.values(result.items) as any[]) { row.available = row.estimated; row.listed = 0; }
          for (const row of Object.values(result.rows) as any[]) if (row.identity === 'listable') { row.free = row.estimated; row.own_listed = 0; }
          result.unchecked = 0;
        }
      }
      return result;
    };
  });
  await page.clock.runFor(30_001);
  await expect(dialog.getByRole('button', { name: /^Send \d+ listings?$/ })).toBeDisabled();
  await expect(price).toHaveValue('99');
  await dialog.getByRole('button', { name: 'Scan game', exact: true }).click();
  await expect(dialog.getByText(/Inventory changed\. Close review/)).toBeVisible();
  await expect(dialog.getByRole('button', { name: 'Check WFM listings', exact: true })).toHaveCount(0);
  await expect(dialog.getByRole('button', { name: 'Close review', exact: true })).toBeVisible();
  await expect(dialog.getByRole('button', { name: /^Send \d+ listings?$/ })).toBeDisabled();
  await expect(price).toHaveValue('99');
});

test('logout blocks Trade Session review until current listings are rechecked', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=session');
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeEnabled();
  await page.getByRole('button', { name: 'Settings', exact: true }).click();
  const account = page.locator('#settings-account');
  await account.getByRole('button', { name: 'Sign out', exact: true }).click();
  await account.getByRole('button', { name: 'Sign out now', exact: true }).click();
  await page.getByRole('button', { name: 'Trade Session', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeDisabled();
  await expect(page.getByText('Sign in to warframe.market to check your current listings before posting.', { exact: false })).toBeVisible();
  await page.evaluate(() => {
    const w = window as any;
    const original = w.__TAURI__.core.invoke;
    w.__TAURI__.core.invoke = async (command: string, args: any) => {
      if (command === 'wfm_auth_status') return { logged_in: true, unlocked: true };
      const result = await original(command, args);
      if (command === 'protection_state') {
        for (const row of Object.values(result.items) as any[]) { row.listed = 0; row.available = row.estimated; }
        for (const row of Object.values(result.rows) as any[]) if (row.identity === 'listable') { row.free = row.estimated; row.own_listed = 0; }
        result.unchecked = 0;
      }
      return result;
    };
  });
  await page.getByRole('button', { name: 'Sign in to warframe.market', exact: true }).click();
  await expect(page.getByRole('button', { name: 'Review batch', exact: true })).toBeEnabled();
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} quantity failure has one recovery notice and keeps the editor accessible`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=logged-out');
    await page.getByRole('button', { name: /^Opportunities\s/ }).click();
    const keeping = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    await expect(keeping).toContainText('✓ Applied');
    await page.evaluate(() => {
      const w = window as any;
      const original = w.__TAURI__.core.invoke;
      w.__TAURI__.core.invoke = (command: string, args: unknown) => command === 'protection_state'
        ? Promise.reject(new Error('Inventory quantities are invalid. Scan again or restore a valid backup.'))
        : original(command, args);
    });
    await keeping.getByText('Quantity details', { exact: true }).click();
    await keeping.getByRole('button', { name: 'Recheck quantities', exact: true }).click();
    await expect(page.getByRole('alert')).toHaveCount(1);
    await expect(page.getByRole('alert')).toContainText('We can’t calculate what you can sell yet');
    await expect(page.getByRole('alert').getByRole('button', { name: 'Scan game again' })).toBeVisible();
    await expect(page.getByText('No picks clear the bar right now.')).toHaveCount(0);
    await expect(keeping).not.toContainText('✓ Applied');
    await keeping.getByText('Quantity details', { exact: true }).click();
    for (const [width, height] of [[1440, 900], [900, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await page.screenshot({ path: info.outputPath(`quantity-error-${theme}-${width}.png`) });
    }
    const edit = keeping.getByRole('button', { name: 'Change what I keep' });
    await edit.click();
    const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
    await expect(dialog).toBeVisible();
    await dialog.getByRole('searchbox').fill('primed');
    const item = dialog.getByRole('combobox', { name: 'Item to keep', exact: true });
    await item.click();
    await expect(dialog.getByRole('listbox', { name: 'Item to keep' }).getByRole('option')).toContainText(['Choose an owned item', 'Primed Flow']);
    // The first Escape closes only the open list and leaves the editor up.
    await page.keyboard.press('Escape');
    await expect(dialog.getByRole('listbox')).toHaveCount(0);
    await expect(dialog).toBeVisible();
    await expect(item).toBeFocused();
    await page.keyboard.press('Escape');
    await expect(dialog).not.toBeVisible();
    await expect(edit).toBeFocused();
  });
}

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} a ranked listing past the copies owned needs review, not applied`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.goto('/?preview-desktop&sample=logged-out');
    await page.getByRole('button', { name: /^Opportunities\s/ }).click();
    const keeping = page.getByRole('region', { name: 'What I’m keeping', exact: true });
    await expect(keeping).toContainText('✓ Applied');
    await page.evaluate(() => {
      const w = window as any;
      const original = w.__TAURI__.core.invoke;
      w.__TAURI__.core.invoke = async (command: string, args: unknown) => {
        const result = await original(command, args);
        if (command !== 'protection_state') return result;
        const over = { owned: 3, protected: 1, estimated: 2, listed: 3, available: 0, own_listed: 3 };
        return { ...result, ranked: { ...result.ranked, arcane_energize: { 5: over } }, conflicts: true };
      };
    });
    await keeping.getByText('Quantity details', { exact: true }).click();
    await keeping.getByRole('button', { name: 'Recheck quantities', exact: true }).click();
    await expect(keeping.locator('.keep-status')).toHaveText('Some quantities need review');
    await expect(page.getByText('Some keep rules or existing listings exceed the copies you own.', { exact: false })).toBeVisible();
    for (const [width, height] of [[1440, 900], [1200, 480], [320, 480]]) {
      await page.setViewportSize({ width, height });
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      await page.screenshot({ path: info.outputPath(`ranked-conflict-${theme}-${width}.png`) });
    }
  });
}

// "Review the goal" opens the Keep editor from wherever it is pressed: Gaming
// Mode shows the desktop layout for it without saving that as the player's
// layout, and a view without the keep strip gives way to Sell.
test('Review the goal opens the Keep editor from Gaming Mode on a view without the keep strip', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&gaming&sample=goal-unresolved');
  const layout = () => page.evaluate(() => (window as unknown as { __TAURI_INTERNALS__: { invoke(cmd: string, args: unknown): Promise<string | null> } })
    .__TAURI_INTERNALS__.invoke('get_setting', { key: 'layout' }));
  // The way into Gaming Mode on a Steam Deck: Settings, then back to gaming,
  // which leaves Settings as the desktop view.
  await page.getByRole('tab', { name: 'Setup' }).click();
  await page.getByRole('button', { name: 'Use desktop layout' }).click();
  await page.locator('.sidebar').getByRole('button', { name: 'Settings', exact: true }).click();
  await page.getByRole('button', { name: 'Use controller layout' }).click();
  await expect(page.locator('html')).toHaveAttribute('data-layout', 'gaming');
  expect(await layout()).toBe('gaming');

  await page.getByRole('button', { name: /Review the goal/ }).first().click();
  await expect(page.locator('dialog.keep-dialog')).toBeVisible();
  await expect(page.locator('html')).toHaveAttribute('data-layout', 'desktop');
  expect(await layout()).toBe('gaming');
  // The goal notice says what to do; the listings note would contradict it.
  await page.keyboard.press('Escape');
  await expect(page.getByText(/choose another goal or none/).first()).toBeVisible();
  await expect(page.getByText('Check WFM listings before posting', { exact: false })).toHaveCount(0);
});

test('the keep editor lines a rule\'s controls and the dialog actions on one level', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=protection');
  await page.getByRole('button', { name: 'Change what I keep', exact: true }).click();
  const dialog = page.getByRole('dialog', { name: 'What I’m keeping', exact: true });
  await expect(dialog).toBeVisible();
  await pickOption(dialog.getByRole('combobox', { name: 'Item to keep', exact: true }), 'primed_flow');
  const row = dialog.getByRole('listitem').filter({ hasText: 'Primed Flow' });
  const middle = async (part: Locator) => { const box = (await part.boundingBox())!; return Math.round(box.y + box.height / 2); };
  const quantity = await middle(row.getByRole('spinbutton'));
  expect(Math.abs(await middle(row.getByText('Primed Flow', { exact: true })) - quantity)).toBeLessThanOrEqual(1);
  expect(Math.abs(await middle(row.getByRole('button')) - quantity)).toBeLessThanOrEqual(1);
  // Footer actions sit on one baseline at the bottom-right, secondary before primary.
  const cancel = await dialog.getByRole('button', { name: 'Cancel', exact: true }).boundingBox();
  const save = await dialog.getByRole('button', { name: 'Save keep rules', exact: true }).boundingBox();
  const dialogBox = await dialog.boundingBox();
  expect(cancel).not.toBeNull();
  expect(save).not.toBeNull();
  expect(save!.x).toBeGreaterThan(cancel!.x);
  expect(Math.round(cancel!.y)).toBe(Math.round(save!.y));
  expect(Math.round(cancel!.height)).toBe(Math.round(save!.height));
  const contentRight = dialogBox!.x + dialogBox!.width - 25; // 24px padding + 1px border
  expect(Math.abs((save!.x + save!.width) - contentRight)).toBeLessThanOrEqual(2);
});
