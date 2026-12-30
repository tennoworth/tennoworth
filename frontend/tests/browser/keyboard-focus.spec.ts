import { expect, test, type Page } from '@playwright/test';
import published from '../../public/announcements.json' with { type: 'json' };
import { marketFile, ownInLargeSample } from './market-file';

// Focus is never dropped to the page: each control that removes, hides or
// disables itself hands focus on, and keyboard-only paths work end to end.

const heading = (page: Page) => page.locator('main.workspace h2:visible').first();

async function shell(page: Page, sample = '', extra = '') {
  await page.goto(`/?preview-desktop&sample=${sample}${extra}`);
  await expect(page.locator('.sidebar').getByRole('button', { name: /^Routines/ })).toBeVisible({ timeout: 30_000 });
}
async function openView(page: Page, name: string) {
  await page.locator('.sidebar').getByRole('button', { name: new RegExp(`^${name}`) }).first().click();
}

test('dismissing a banner or prompt hands focus to the view', async ({ page }) => {
  await shell(page, 'feedback-update-error');
  const dismissUpdate = page.getByRole('button', { name: 'Dismiss update notice' });
  await dismissUpdate.focus();
  await page.keyboard.press('Enter');
  await expect(heading(page)).toBeFocused();

  await page.getByRole('button', { name: 'Refresh ▾', exact: true }).click();
  await page.getByTestId('desktop-scan').click();
  const error = page.getByRole('alert', { name: 'Inventory unavailable' });
  await error.getByRole('button', { name: 'Dismiss scan error' }).focus();
  await page.keyboard.press('Enter');
  await expect(error).toHaveCount(0);
  await expect(heading(page)).toBeFocused();

  // The support note keeps out of November and December.
  await page.clock.setFixedTime(new Date(2027, 2, 1, 12));
  await shell(page, 'support-prompt');
  await page.getByRole('button', { name: 'Got it' }).focus();
  await page.keyboard.press('Enter');
  await expect(heading(page)).toBeFocused();
  const notNow = page.getByRole('button', { name: 'Not this year' });
  await notNow.focus();
  await page.keyboard.press('Enter');
  await expect(notNow).toHaveCount(0);
  await expect(heading(page)).toBeFocused();
});

test('dismissing a market announcement hands focus to the view', async ({ page }) => {
  await page.clock.setFixedTime(new Date('2026-10-12T00:00:00Z'));
  await shell(page, 'announcements');
  const title = published.messages[0].title;
  const banner = page.getByRole('region', { name: title, exact: true });
  await banner.getByRole('button', { name: `Dismiss ${title}`, exact: true }).focus();
  await page.keyboard.press('Enter');
  await expect(banner).toHaveCount(0);
  await expect(heading(page)).toBeFocused();
});

test('Review report opens the feedback dialog on Report a bug', async ({ page }) => {
  await shell(page, 'crash');
  await page.getByRole('button', { name: 'Review report' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('link', { name: /^Report a bug/ })).toBeFocused();
});

test('Routines edit, add and limit keep the keyboard in place', async ({ page }) => {
  await shell(page);
  await openView(page, 'Routines');
  const panel = page.locator('.routine-checklist');
  const edit = panel.getByRole('button', { name: /^Edit / }).first();
  const name = (await edit.getAttribute('aria-label'))!.replace(/^Edit /, '');
  await edit.focus();
  await page.keyboard.press('Enter');
  const field = panel.getByRole('textbox', { name: 'Item text' });
  await expect(field).toBeFocused();
  await page.keyboard.type('Changed');
  await page.keyboard.press('Escape');
  await expect(panel.getByRole('button', { name: `Edit ${name}` })).toBeFocused();
  await page.keyboard.press('Enter');
  await page.keyboard.type('Renamed item');
  await page.keyboard.press('Enter');
  await expect(panel.getByRole('button', { name: 'Edit Renamed item' })).toBeFocused();

  await panel.getByRole('button', { name: 'Monthly', exact: true }).click();
  const goal = panel.getByRole('textbox', { name: 'Add a monthly goal' });
  await goal.fill('List three ranked mods');
  await goal.press('Enter');
  await expect(panel.getByText('List three ranked mods', { exact: true })).toBeVisible();
  await expect(goal).toBeFocused();
  await expect(goal).toHaveValue('');

  await panel.locator('.checklist-items input[type="checkbox"]').first().check();
  await expect(panel.locator('.done-mark')).toHaveText('Completed');
});

test('Notifications keep focus after Mark all read and move it to the opened view', async ({ page }) => {
  await shell(page, 'notifications');
  await openView(page, 'Notifications');
  await page.getByRole('button', { name: 'Mark all read' }).focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('button', { name: 'Mark all read' })).toBeDisabled();
  // Focus moves to the Unread only box beside it, never to Clear history.
  await expect(page.getByRole('checkbox', { name: 'Unread only' })).toBeFocused();
  const open = page.locator('.notification-entry').getByRole('button').filter({ hasText: /^(Review|Open|See)/ }).first();
  await open.focus();
  await page.keyboard.press('Enter');
  await expect(heading(page)).toBeFocused();
});

test('Escape cancels a Delete armed in the Fix column', async ({ page }) => {
  await shell(page, 'orders-unowned');
  await openView(page, 'My orders');
  const fix = page.locator('td.fix');
  await fix.getByRole('button', { name: 'Delete' }).first().focus();
  await page.keyboard.press('Enter');
  // The confirmation opens on its safe choice, so a second Enter keeps the order.
  await expect(fix.getByRole('button', { name: 'Cancel delete' })).toBeFocused();
  await expect(fix.getByRole('button', { name: 'Confirm' })).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(fix.getByRole('button', { name: 'Confirm' })).toHaveCount(0);
  await expect(fix.getByRole('button', { name: 'Delete' }).first()).toBeFocused();
});

test('dismissing an order error returns focus to its price, not to a fading toast', async ({ page }) => {
  await shell(page, 'orders-unowned');
  await openView(page, 'My orders');
  await page.locator('.orders-table .delete[data-order]').first().click();
  await page.locator('.orders-table .confirm-pair .bad').first().click();
  await page.locator('.orders-table button.edit[data-order]').first().click();
  const price = page.locator('.orders-table input.price-input').first();
  await price.fill('99999999');
  await price.press('Enter');
  await expect(page.locator('.toast')).toHaveCount(2);
  await page.locator('.toast.error .toast-dismiss').focus();
  await page.keyboard.press('Enter');
  await expect(price).toBeFocused();
  // The confirmation fades; focus stays where it was put.
  await expect(page.locator('.toast')).toHaveCount(0, { timeout: 8000 });
  await expect(price).toBeFocused();
});

test('Sell tag list closes on Escape from a tag, and a row badge list opens by its button', async ({ page }) => {
  // A vaulted set well above its usual price says Sell now beside its name,
  // which leaves its Set and Vaulted tags one place.
  await marketFile(page, (market) => {
    const price = (plat: number, usual = plat) => ({ avg: plat, low_sell: plat, low5_avg: plat, low20_avg: plat, top_buy: plat - 2, median_now: plat, median_90d: usual, medians_7d: Array(7).fill(plat), donch_top_90d: plat, donch_bot_90d: usual / 2, vol: 80, vol_28d: 50, buys: 5, sells: 20, ratio: 0.25 });
    for (const part of ['blueprint', 'blade', 'handle']) ownInLargeSample(market, `guandao_prime_${part}`, price(8));
    Object.assign(market.items.guandao_prime_set!, price(60, 50));
    market.vault_status.guandao_prime_set = 'vaulted';
  });
  await shell(page, 'large');
  const more = page.locator('.tagchips > button.tags-more');
  await more.focus();
  await page.keyboard.press('Enter');
  await page.locator('#all-tags button.chip').first().focus();
  await page.keyboard.press('Escape');
  await expect(page.locator('#all-tags')).toHaveCount(0);
  await expect(more).toBeFocused();

  await page.locator('.presets-row button', { hasText: 'Sets' }).click();
  const badge = page.locator('.fit-planned tbody tr', { hasText: 'Guandao Prime Set' }).locator('.badge-overflow-btn');
  await badge.scrollIntoViewIfNeeded();
  await badge.focus();
  await page.keyboard.press('Enter');
  await expect(badge).toHaveAttribute('aria-expanded', 'true');
  const popover = page.locator('.badge-overflow-popover');
  const [at, box] = [await badge.boundingBox(), await popover.boundingBox()];
  expect(Math.abs(box!.x - at!.x)).toBeLessThan(8);
  expect(box!.y >= at!.y + at!.height - 1 || box!.y + box!.height <= at!.y + 1).toBe(true);
  expect(Math.min(Math.abs(box!.y - (at!.y + at!.height)), Math.abs(box!.y + box!.height - at!.y))).toBeLessThan(12);
  await page.keyboard.press('Escape');
  await expect(popover).toHaveCount(0);
  await expect(badge).toBeFocused();
});

test('Trade Session compares buyers under the row, with a visible focus mark', async ({ page }) => {
  await shell(page, 'session');
  const compare = page.locator('.compare-buyers').first();
  await compare.focus();
  await page.keyboard.press('Enter');
  const title = page.locator('tr.drawer-row .buyer-alternatives h3');
  await expect(title).toBeFocused();
  expect(await title.evaluate((el) => getComputedStyle(el).outlineStyle)).not.toBe('none');
  await page.keyboard.press('Escape');
  await expect(compare).toBeFocused();
});

test('Retry scan keeps focus while it scans, and Report a bug opens on the bug option', async ({ page }) => {
  await shell(page);
  await page.getByRole('button', { name: /^Refresh/ }).click();
  await page.getByRole('button', { name: 'Scan game' }).click();
  const retry = page.getByRole('button', { name: /^(Retry scan|Scanning)/ });
  await retry.focus();
  await page.keyboard.press('Enter');
  // The scan clears its last error as it starts; the notice stays until it settles.
  await expect(retry).toBeFocused();
  await expect(retry).toHaveText('Retry scan');
  await expect(retry).toBeFocused();
  await page.locator('section.ui-notice').getByRole('button', { name: 'Report a bug' }).click();
  await expect(page.getByRole('link', { name: /^Report a bug/ })).toBeFocused();
});

test('Comps in the offer’s answer opens them and takes focus there', async ({ page }) => {
  await shell(page);
  await openView(page, 'Rivens');
  await page.getByRole('button', { name: /^Check offer / }).nth(1).click();
  await page.getByTestId('offer-check').getByRole('spinbutton').fill('20');
  const comps = page.getByTestId('offer-answer').getByRole('button', { name: 'Comps' });
  await comps.focus();
  await page.keyboard.press('Enter');
  const drawer = page.getByTestId('comps-drawer');
  await expect(drawer).toBeFocused();
  await expect(drawer.getByTestId('comps-sample')).toBeVisible();
  await expect(page.locator('tr:has([data-testid="offer-check"]) + tr [data-testid="comps-drawer"]')).toHaveCount(1);
  await comps.focus();
  await page.keyboard.press('Enter');
  await expect(drawer).toBeFocused();
});

test('every riven row names its buttons after its own riven', async ({ page }) => {
  await shell(page);
  await openView(page, 'Rivens');
  const comps = page.locator('.acts').getByRole('button', { name: /^Comps / });
  await expect(comps.first()).toHaveAccessibleName(/^Comps Acceltra /);
  const names: string[] = [];
  for (const button of await page.locator('.acts button[aria-expanded]').all()) {
    names.push(await button.evaluate((el) => (el.getAttribute('aria-labelledby') ?? '').split(' ')
      .map((id) => document.getElementById(id)?.textContent?.replace(/\s+/g, ' ').trim()).join(' ')));
  }
  expect(names.length).toBeGreaterThan(2);
  expect(new Set(names).size).toBe(names.length);
});

test('help sheet shows its shortcuts setting as a control, in the page language', async ({ page }) => {
  await page.setViewportSize({ width: 880, height: 700 });
  await page.goto('/?preview-desktop&sample&lang=pseudo');
  const open = page.locator('.keyboard-tools button').first();
  await expect(open).not.toHaveText(/^Keyboard shortcuts/);
  await open.click();
  const label = page.locator('dialog.keyboard-dialog .enable-shortcuts');
  expect(await label.evaluate((el) => getComputedStyle(el).textTransform)).toBe('none');
});

test('live regions are in the page before their first message', async ({ page }) => {
  await shell(page, 'orders-unowned');
  expect(await page.locator('.statusbar [role="status"]').count()).toBeGreaterThan(0);
  await openView(page, 'My orders');
  await expect(page.locator('.toast-group[role="alert"]')).toHaveCount(1);
  await expect(page.locator('.toast-group[role="status"]')).toHaveCount(1);
});

test('Gaming Mode lets the cursor walk blocked picks', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/?preview-desktop&sample=keyring-unavailable&gaming');
  const notice = page.locator('.gm-notice .gm-action.primary');
  await expect(notice).toBeVisible({ timeout: 30_000 });
  const rows = page.locator('.gm-row');
  await expect(rows.first()).toBeVisible();
  expect(await rows.first().evaluate((el) => getComputedStyle(el).opacity)).toBe('1');
  await notice.focus();
  await page.keyboard.press('ArrowDown');
  await expect(rows.first()).toBeFocused();
  // A on a blocked pick only moves the cursor to the notice, whose label says
  // what will happen; nothing opens.
  await page.keyboard.press('Enter');
  await expect(notice).toBeFocused();
  await expect(page.locator('dialog[open]')).toHaveCount(0);
});
