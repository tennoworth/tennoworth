import { expect, test, type Page } from '@playwright/test';

/**
 * Sell, the navigation and My orders describe the same listings, so what one
 * changes the others say too, without My orders having to be opened first.
 * The preview's account forgets what is sent to it; here it remembers, and
 * `website` changes it as another client would.
 */
async function rememberOrders(page: Page) {
  await page.addInitScript(() => {
    type Order = Record<string, unknown> & { id: string; slug: string; rank?: number | null; side: string };
    type Invoke = (command: string, args?: any) => Promise<any>;
    let orders: Order[] | null = null;
    let made = 0;
    const asked = { fetch_orders: 0, protection_state: 0, failing: false, unseen: false };
    // A listing sent here that reads do not show yet, while `unseen` is set.
    const readBack = () => structuredClone(orders!.filter(o => !asked.unseen || !o.id.startsWith('made-')));
    const listeners = new Map<string, Set<(event: unknown) => void>>();
    Object.assign(window, { asked, website: {
      edit: (slug: string, patch: object) => { for (const o of orders ?? []) if (o.slug === slug) Object.assign(o, patch); },
      remove: (slug: string) => { orders = (orders ?? []).filter(o => o.slug !== slug); },
    }, nativeEvent: (name: string, payload: unknown) => listeners.get(name)?.forEach(fn => fn({ payload })) });
    const wrap = (invoke: Invoke): Invoke => async (command, args) => {
      orders ??= command === 'fetch_orders' || command === 'protection_state' || command === 'submit_plan' ? structuredClone((await invoke('fetch_orders')).orders) : null;
      if (!orders) return invoke(command, args);
      if (command === 'fetch_orders') { asked.fetch_orders += 1; return { orders: readBack(), unread: [] }; }
      if (command === 'protection_state') {
        asked.protection_state += 1;
        const state = await invoke(command, args);
        if (asked.failing) return { ...state, account: { status: 'failed', error: { code: 'wfm', message: 'offline' } } };
        return { ...state, account: { status: 'read', orders: readBack(), unread: [] } };
      }
      if (command === 'submit_plan') {
        return { plan_id: 'plan', results: args.items.map((item: any) => {
          const open = orders!.find(o => o.slug === item.slug && (o.rank ?? 0) === (item.rank ?? 0) && o.side === 'sell');
          if (open) { Object.assign(open, { platinum: item.platinum, quantity: item.quantity }); return { slug: item.slug, status: 'ok', action: 'updated', order_id: open.id }; }
          const order = { id: `made-${++made}`, item_id: item.slug, slug: item.slug, name: 'Primed Flow', side: 'sell', platinum: item.platinum, quantity: item.quantity, per_trade: item.per_trade ?? null, visible: false, rank: item.rank ?? null, subtype: item.subtype ?? null };
          orders!.push(order);
          return { slug: item.slug, status: 'ok', action: 'created', order_id: order.id };
        }) };
      }
      if (command === 'update_order') { Object.assign(orders.find(o => o.id === args.orderId)!, args.patch); return { order_id: args.orderId, status: 'ok' }; }
      if (command === 'delete_order') { orders = orders.filter(o => o.id !== args.orderId); return null; }
      return invoke(command, args);
    };
    const listenIn = (value: any) => {
      value.event = { ...value.event, listen: async (name: string, fn: (event: unknown) => void) => {
        const heard = listeners.get(name) ?? new Set(); heard.add(fn); listeners.set(name, heard);
        return () => heard.delete(fn);
      } };
    };
    const over = (key: string, install: (value: any) => void) => {
      let held: unknown;
      Object.defineProperty(window, key, { configurable: true, get: () => held, set: (value) => { install(value); held = value; } });
    };
    over('__TAURI_INTERNALS__', (value) => { if (value?.invoke) value.invoke = wrap(value.invoke); });
    over('__TAURI__', (value) => { if (value?.core?.invoke) value.core = { ...value.core, invoke: wrap(value.core.invoke) }; listenIn(value); });
  });
}

const cell = (page: Page, label: string) => page.locator('.view-pane:not([hidden]) .ui-totals > *', { hasText: label });
const open = (page: Page, view: RegExp) => page.locator('.sidebar').getByRole('button', { name: view }).click();

test('Sell counts the listings before My orders is opened', async ({ page }) => {
  await page.goto('/?preview-desktop&sample=orders-unowned');
  await expect(cell(page, 'Needs fixing')).toContainText('1');
  await expect(page.locator('.sidebar').getByRole('button', { name: /^My orders/ }).locator('.badge')).toHaveText('1');
  await open(page, /^My orders/);
  await expect(page.getByRole('region', { name: 'My WFM listings' }).getByText('1 not owned')).toBeVisible();
  await expect(cell(page, 'Needs fixing')).toContainText('1');
});

/** Lists the Primed Flow pick and closes the review; its row says so. */
async function listPick(page: Page, before?: () => Promise<unknown>) {
  await page.goto('/?preview-desktop&sample');
  const pick = page.getByRole('button', { name: 'List Primed Flow on WFM' });
  await expect(pick).toBeVisible();
  await before?.();
  await pick.click();
  const review = page.getByRole('dialog');
  const send = review.getByRole('button', { name: /^Send \d+ listings?$/ });
  await expect(send).toBeEnabled();
  const { protection_state } = await readsOf(page);
  await send.click();
  await expect(review.locator('p.lead').first()).toContainText(/created|updated/);
  // The send is read back at once, with the review still open.
  await expect.poll(async () => (await readsOf(page)).protection_state).toBeGreaterThan(protection_state);
  await page.keyboard.press('Escape');
  const receipt = page.locator('.rs.receipt');
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  return { pick, receipt };
}
const soldElsewhere = { id: 1, trade: { partner: 'x', kind: 'sale', plat: 30, items: [], log_stamp: null }, adjusted: [], closed: [] };
const native = (page: Page, name: string, payload?: unknown) => page.evaluate(([event, value]) => (window as any).nativeEvent(event, value), [name, payload] as const);
const readsOf = (page: Page) => page.evaluate(() => ({ ...(window as any).asked }));

// Sell is where the player acts on a listing, so it learns of a change made
// anywhere else by itself.
test('Sell follows a listing changed or taken down outside the app, without My orders', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  const before = (await readsOf(page)).fetch_orders;

  await page.evaluate(() => (window as any).website.edit('primed_flow', { platinum: 81, visible: true, per_trade: null }));
  await native(page, 'inventory-changed');
  await expect(receipt).toContainText('81p');
  await expect(receipt.getByRole('button', { name: /Make visible/ })).toHaveCount(0);

  await page.evaluate(() => (window as any).website.remove('primed_flow'));
  await native(page, 'trade-detected', soldElsewhere);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
  // The holdings read carried the orders: no request of their own.
  expect((await readsOf(page)).fetch_orders).toBe(before);
});

test('Sell reads the orders back after a sale even when the first read fails', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);
  await page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.failing = true; });
  await native(page, 'trade-detected', soldElsewhere);
  await page.clock.runFor(1_000);
  await expect(receipt).toBeVisible();
  await page.evaluate(() => { (window as any).asked.failing = false; });
  await page.clock.runFor(3 * 60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing the market does not show yet stays listed for a minute, not longer', async ({ page }) => {
  await page.clock.install();
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page, () => page.evaluate(() => { (window as any).website.remove('primed_flow'); (window as any).asked.unseen = true; }));
  await page.clock.runFor(20_000);
  await expect(receipt).toBeVisible();
  await expect(pick).toHaveCount(0);
  await page.clock.runFor(60_000);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});

test('a listing edited or deleted in My orders changes its receipt in Sell', async ({ page }) => {
  await rememberOrders(page);
  const { pick, receipt } = await listPick(page);

  await open(page, /^My orders/);
  const row = page.locator('.orders-table tr', { hasText: 'Primed Flow' });
  await row.locator('button.edit').click();
  await row.locator('.price-input').fill('77');
  await page.keyboard.press('Enter');
  await expect(row.locator('.price-input')).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toContainText('77p');

  await open(page, /^My orders/);
  await row.getByRole('button', { name: /^Delete/ }).click();
  await row.getByRole('button', { name: 'Confirm' }).click();
  await expect(row).toHaveCount(0);
  await open(page, /^Sell/);
  await expect(receipt).toHaveCount(0);
  await expect(pick).toBeVisible();
});
