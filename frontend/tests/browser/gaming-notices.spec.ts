// What the controller layout says about data it cannot stand behind: how old
// the scan is, old prices, a scan that failed, and prices not checked live.
import { expect, test, type Page } from '@playwright/test';

const SIZES = [{ width: 1280, height: 800 }, { width: 1200, height: 480 }, { width: 1920, height: 1080 }];

/** Answers a command here instead of in the preview: `hang`, `fail`, or what
 *  the function in `window.answers` returns. */
async function answering(page: Page, first: Record<string, string>) {
  await page.addInitScript((answers) => {
    type Invoke = (command: string, args?: any) => Promise<unknown>;
    (window as any).answers = answers;
    const wrap = (invoke: Invoke): Invoke => (command, args) => {
      const answer = (window as any).answers[command];
      if (answer === 'hang') return new Promise(() => {});
      if (answer === 'fail') return Promise.reject({ code: 'wfm', message: 'It did not answer.' });
      if (answer === 'partly') return Promise.resolve(args.queries.map((q: any, i: number) => ({ ...q, sells: [], buys: [], low_sell: null, top_buy: null, error: i === 0 ? 'timed out' : null })));
      if (answer === 'alone') return Promise.resolve(args.queries.map((q: any) => ({ ...q, sells: [], buys: [], low_sell: null, top_buy: null, error: null })));
      if (answer === 'slow') return invoke(command, args).then((read: any) => {
        const slow = { orders: [{ id: 'slow', item_id: 'relic', slug: 'meso_v6_relic', name: 'Meso V6 Relic', side: 'sell', platinum: 120, quantity: 1, per_trade: null, visible: true, rank: null, subtype: 'intact' }], unread: [] };
        return command === 'fetch_orders' ? slow : { ...read, account: { status: 'read', ...slow } };
      });
      if (answer === 'none') return invoke(command, args).then((read: any) => {
        const none = { orders: [], unread: [] };
        return command === 'fetch_orders' ? none : { ...read, account: { status: 'read', ...none } };
      });
      return invoke(command, args);
    };
    for (const key of ['__TAURI_INTERNALS__', '__TAURI__']) {
      let held: any;
      Object.defineProperty(window, key, { configurable: true, get: () => held, set: (value) => {
        held = value && { ...value, ...(value.invoke ? { invoke: wrap(value.invoke) } : {}), ...(value.core ? { core: { ...value.core, invoke: wrap(value.core.invoke) } } : {}) };
      } });
    }
  }, first);
}
const answer = (page: Page, command: string, how: string | null) => page.evaluate(([command, how]) => { (window as any).answers[command!] = how; }, [command, how]);

async function oldPrices(page: Page, days: number) {
  await page.route('**/market.json', async (route) => {
    const response = await route.fetch();
    await route.fulfill({ response, json: { ...await response.json(), updated_at: new Date(Date.now() - days * 86_400_000).toISOString() } });
  });
}
const sideways = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1);

for (const theme of ['light', 'dark'] as const) {
  test(`${theme}: Gaming Mode gives the scan's age, warns of old prices, and says when a scan failed`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await page.setViewportSize(SIZES[0]!);
    await oldPrices(page, 9);
    await answering(page, { scan_inventory: 'fail' });
    await page.goto('/?preview-desktop&gaming&sample=session');
    const status = page.locator('.gm-status');
    await expect(status).toContainText(/Scanned (just now|\d+ (min|h|d) ago)/);
    await expect(page.getByText('this market snapshot was updated 9 d ago')).toBeVisible();
    const pick = page.locator('.gm-list .gm-row').first();
    await expect(pick).toBeVisible();

    // Y scans from any section, as Setup's button does; the failure shows on
    // all of them.
    await page.getByRole('tab', { name: 'Setup' }).click();
    await page.getByRole('button', { name: /Scan inventory now/ }).click();
    const notice = page.getByTestId('gaming-scan-notice');
    await expect(notice).toBeVisible();
    await page.getByRole('tab', { name: 'Ledger' }).click();
    await expect(notice).toContainText('Your inventory couldn’t be refreshed');
    await expect(notice).toContainText('It did not answer.');
    await expect(status).toContainText('Last refresh failed');
    await page.getByRole('tab', { name: 'Sell now' }).click();
    for (const size of SIZES) {
      await page.setViewportSize(size);
      await expect(notice).toBeVisible();
      await expect(page.getByText('this market snapshot was updated 9 d ago')).toBeVisible();
      expect(await sideways(page)).toBe(true);
      await page.screenshot({ path: info.outputPath(`scan-failed-${theme}-${size.width}x${size.height}.png`) });
    }
    await notice.getByRole('button', { name: 'Dismiss' }).focus();
    await page.keyboard.press('Enter');
    await expect(notice).toHaveCount(0);
    await expect(pick).toBeFocused();
    await expect(status).toContainText('Last refresh failed');
  });
}

test('Gaming Mode says nothing about prices that are current', async ({ page }) => {
  await oldPrices(page, 0);
  await page.goto('/?preview-desktop&gaming&sample=session');
  await expect(page.locator('.gm-list .gm-row').first()).toBeVisible();
  await expect(page.getByText('Prices may be outdated')).toHaveCount(0);
  await expect(page.getByTestId('gaming-scan-notice')).toHaveCount(0);
});

for (const theme of ['light', 'dark'] as const) {
  test(`${theme}: Orders calls prices good only after a live check answered for all of them`, async ({ page }, info) => {
    await page.emulateMedia({ colorScheme: theme });
    await answering(page, { live_top_prices: 'hang' });
    await page.setViewportSize(SIZES[0]!);
    await page.goto('/?preview-desktop&gaming&sample=populated');
    const head = page.locator('.gm-pane:not([hidden]) .gm-head');
    const notice = page.locator('.gm-pane:not([hidden]) .gm-notice[data-tone="bad"]');
    const visit = async () => {
      await page.getByRole('tab', { name: 'Watches' }).click();
      await page.getByRole('tab', { name: 'Orders' }).click();
    };
    const shots = async (name: string) => {
      for (const size of SIZES) {
        await page.setViewportSize(size);
        expect(await sideways(page)).toBe(true);
        await page.screenshot({ path: info.outputPath(`orders-${name}-${theme}-${size.width}x${size.height}.png`) });
      }
      await page.setViewportSize(SIZES[0]!);
    };
    await visit();
    await expect(head).toContainText('checking prices…');
    await expect(head).not.toContainText('all priced well');
    await shots('checking');

    await page.reload();
    await answer(page, 'live_top_prices', 'fail');
    await visit();
    await expect(notice).toContainText('Live check failed: It did not answer.');
    await expect(head).not.toContainText('all priced well');
    await shots('failed');

    await answer(page, 'live_top_prices', 'partly');
    await notice.getByRole('button', { name: 'Try again' }).focus();
    await page.keyboard.press('Enter');
    await expect(notice).toContainText('Live prices are missing for 1 listing');
    await expect(head).not.toContainText('all priced well');
    await expect(notice.getByRole('button', { name: 'Try again' })).toBeFocused();

    await answer(page, 'live_top_prices', 'alone');
    await page.keyboard.press('Enter');
    await expect(notice).toHaveCount(0);
    await expect(head).toContainText('all priced well');
    await expect(page.locator('.gm-pane:not([hidden]) .gm-list .gm-row').first()).toBeFocused();
    await shots('fine');

    // Neither an earlier check nor a listing since taken down speaks for a
    // later look.
    await answer(page, 'live_top_prices', 'fail');
    await visit();
    await expect(notice).toContainText('Live check failed');
    await expect(head).not.toContainText('all priced well');
    await answer(page, 'live_top_prices', 'alone');
    await visit();
    await expect(head).toContainText('all priced well');
    for (const read of ['fetch_orders', 'protection_state']) await answer(page, read, 'none');
    await visit();
    await expect(head).toContainText('0 listings');
    await expect(head).not.toContainText('all priced well');
  });
}

// A screen reader's text beside a label is laid out off the table, so it must
// scroll with it instead of widening the page.
test('My orders stays within a phone width with a listing that is slow to sell', async ({ page }) => {
  await answering(page, { fetch_orders: 'slow', protection_state: 'slow' });
  await page.route('**/market.json', async (route) => {
    const response = await route.fetch();
    const market = await response.json();
    Object.assign(market.items.meso_v6_relic, { avg: 50, low_sell: 50, low5_avg: 50, median_now: 50, median_90d: 50, vol: 0 });
    await route.fulfill({ response, json: market });
  });
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/?preview-desktop&sample=populated');
  await page.locator('.sidebar').getByRole('button', { name: /^My orders/ }).click();
  await expect(page.locator('.orders-table .tag.slow')).toBeAttached();
  expect(await sideways(page)).toBe(true);
});
